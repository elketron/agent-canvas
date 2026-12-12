//! Annotation mark and send-batch operations.

use std::collections::HashSet;

use serde_json::Value;

use super::{
    CanvasStore, MAX_ANNOTATIONS, MAX_BATCHES, MAX_POINTS, MAX_TEXT, NodeIdMapper, finite_round,
    json_num, now_rfc3339, opt_str, short_id,
};
use crate::error::{Error, Result};
use crate::model::{
    Annotation, AnnotationBatch, AnnotationKind, AnnotationStatus, AnnotationView, Canvas,
};
use crate::values::AnnotationColor;

impl CanvasStore {
    /// List annotations of one canvas (or all canvases), optionally filtered by status
    /// (`open`, `sent`, `resolved`, `active`, or `all`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] when `canvas_id` is given and does not exist.
    pub fn list_annotations(
        &mut self,
        canvas_id: Option<&str>,
        status: Option<&str>,
    ) -> Result<Vec<AnnotationView>> {
        let canvases_list: Vec<Canvas> = if let Some(cid) = canvas_id {
            vec![self.get_canvas(cid)?.clone()]
        } else {
            self.canvases.values().cloned().collect()
        };

        let mut out = Vec::new();
        for c in canvases_list {
            for ann in c.annotations.unwrap_or_default() {
                let keep = match status {
                    None | Some("all") => true,
                    Some("active") => ann.status != AnnotationStatus::Resolved,
                    Some("open") => ann.status == AnnotationStatus::Open,
                    Some("sent") => ann.status == AnnotationStatus::Sent,
                    Some("resolved") => ann.status == AnnotationStatus::Resolved,
                    Some(_) => false,
                };
                if keep {
                    out.push(AnnotationView {
                        annotation: ann,
                        canvas_id: c.id.clone(),
                        canvas_name: c.name.clone(),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Add an annotation mark to `canvas_id`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] or [`Error::NotFound`].
    pub fn add_annotation(&mut self, canvas_id: &str, input: &Value) -> Result<Annotation> {
        let _ = self.get_canvas(canvas_id)?;
        let Some(mut ann) = clean_annotation_value(input, None) else {
            return Err(Error::bad_request(
                "kind must be one of pin, text, stroke, arrow, rect",
            ));
        };
        let ts = now_rfc3339();
        ann.id = format!("a-{}", short_id());
        ann.created_at.clone_from(&ts);
        ann.updated_at.clone_from(&ts);

        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        if let Some(nid) = &ann.node_id
            && !canvas.nodes.iter().any(|n| &n.id == nid)
        {
            ann.node_id = None;
        }
        let mut anns = canvas.annotations.take().unwrap_or_default();
        anns.push(ann.clone());
        if anns.len() > MAX_ANNOTATIONS {
            anns = anns.split_off(anns.len() - MAX_ANNOTATIONS);
        }
        canvas.annotations = Some(anns);
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas);
        Ok(ann)
    }

    /// Update an annotation by id.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::BadRequest`].
    pub fn update_annotation(
        &mut self,
        id: &str,
        patch: &Value,
    ) -> Result<(Canvas, Annotation)> {
        let (canvas_id, existing) = self.find_annotation(id)?;
        let mut merged_json =
            serde_json::to_value(&existing).map_err(|e| Error::bad_request(e.to_string()))?;
        if let (Some(base), Some(patch_obj)) = (merged_json.as_object_mut(), patch.as_object()) {
            for (k, v) in patch_obj {
                base.insert(k.clone(), v.clone());
            }
            base.insert("id".to_owned(), Value::String(existing.id.clone()));
            if let Ok(kind_val) = serde_json::to_value(existing.kind) {
                base.insert("kind".to_owned(), kind_val);
            }
        }
        let Some(mut merged) = clean_annotation_value(&merged_json, None) else {
            return Err(Error::bad_request("invalid annotation"));
        };
        let ts = now_rfc3339();
        merged.created_at = existing.created_at;
        merged.updated_at.clone_from(&ts);

        let mut canvas = self
            .canvases
            .get(&canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        if let Some(nid) = &merged.node_id
            && !canvas.nodes.iter().any(|n| &n.id == nid)
        {
            merged.node_id = None;
        }
        if let Some(anns) = &mut canvas.annotations {
            for a in anns.iter_mut() {
                if a.id == id {
                    *a = merged.clone();
                    break;
                }
            }
        }
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, merged))
    }

    /// Delete an annotation by id.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the annotation does not exist.
    pub fn delete_annotation(&mut self, id: &str) -> Result<(Canvas, Annotation)> {
        let (canvas_id, removed) = self.find_annotation(id)?;
        let mut canvas = self
            .canvases
            .get(&canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        if let Some(anns) = &mut canvas.annotations {
            anns.retain(|a| a.id != id);
        }
        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, removed))
    }

    /// Mark open (or specified) annotations as `sent` and record an [`AnnotationBatch`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] when there are no matching marks to send, or [`Error::NotFound`].
    pub fn send_annotations(
        &mut self,
        canvas_id: &str,
        ids: Option<&[String]>,
        message: Option<&str>,
    ) -> Result<(Canvas, AnnotationBatch, Vec<Annotation>)> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;

        let wanted: Option<HashSet<&str>> = ids
            .filter(|v| !v.is_empty())
            .map(|v| v.iter().map(String::as_str).collect());

        let ts = now_rfc3339();
        let mut dispatched = Vec::new();
        if let Some(anns) = &mut canvas.annotations {
            for a in anns.iter_mut() {
                let matches = a.status != AnnotationStatus::Resolved
                    && match &wanted {
                        Some(id_set) => id_set.contains(a.id.as_str()),
                        None => a.status == AnnotationStatus::Open,
                    };
                if matches {
                    a.status = AnnotationStatus::Sent;
                    a.updated_at.clone_from(&ts);
                    dispatched.push(a.clone());
                }
            }
        }
        if dispatched.is_empty() {
            return Err(Error::bad_request("there is nothing to send"));
        }

        let msg: String = message.unwrap_or("").chars().take(MAX_TEXT).collect();
        let batch = AnnotationBatch {
            id: format!("b-{}", short_id()),
            annotation_ids: dispatched.iter().map(|a| a.id.clone()).collect(),
            message: msg,
            at: ts.clone(),
        };
        let mut batches = canvas.annotation_batches.take().unwrap_or_default();
        batches.push(batch.clone());
        if batches.len() > MAX_BATCHES {
            batches = batches.split_off(batches.len() - MAX_BATCHES);
        }
        canvas.annotation_batches = Some(batches);
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, batch, dispatched))
    }

    fn find_annotation(&self, id: &str) -> Result<(String, Annotation)> {
        for canvas in self.canvases.values() {
            if let Some(ann) = canvas
                .annotations
                .as_ref()
                .and_then(|anns| anns.iter().find(|a| a.id == id))
            {
                return Ok((canvas.id.clone(), ann.clone()));
            }
        }
        Err(Error::not_found(format!("annotation \"{id}\" not found")))
    }
}

pub(super) fn clean_annotation_value(
    raw: &Value,
    map_node_id: Option<NodeIdMapper<'_>>,
) -> Option<Annotation> {
    let obj = raw.as_object()?;
    let kind = match obj.get("kind").and_then(Value::as_str)? {
        "pin" => AnnotationKind::Pin,
        "text" => AnnotationKind::Text,
        "stroke" => AnnotationKind::Stroke,
        "arrow" => AnnotationKind::Arrow,
        "rect" => AnnotationKind::Rect,
        _ => return None,
    };
    let node_id = obj
        .get("nodeId")
        .and_then(Value::as_str)
        .and_then(|s| opt_str(Some(s)))
        .and_then(|nid| match map_node_id {
            Some(mapper) => mapper(&nid),
            None => Some(nid),
        });
    let x = json_num(obj.get("x")).unwrap_or(0.0);
    let y = json_num(obj.get("y")).unwrap_or(0.0);
    let points: Vec<f64> = obj
        .get("points")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .take(MAX_POINTS)
                .map(|p| finite_round(p.as_f64()).unwrap_or(0.0))
                .collect()
        });
    let color = AnnotationColor::parse_or_default(obj.get("color").and_then(Value::as_str))
        .into_inner();
    let status = match obj.get("status").and_then(Value::as_str) {
        Some("sent") => AnnotationStatus::Sent,
        Some("resolved") => AnnotationStatus::Resolved,
        _ => AnnotationStatus::Open,
    };
    let ts = now_rfc3339();
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .map_or_else(|| ts.clone(), str::to_owned);
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .map_or_else(|| created_at.clone(), str::to_owned);
    Some(Annotation {
        id: opt_str(obj.get("id").and_then(Value::as_str))
            .unwrap_or_else(|| format!("a-{}", short_id())),
        kind,
        text: obj
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(MAX_TEXT)
            .collect(),
        node_id,
        x,
        y,
        ax: json_num(obj.get("ax")).unwrap_or(x),
        ay: json_num(obj.get("ay")).unwrap_or(y),
        w: json_num(obj.get("w")).unwrap_or(0.0).max(0.0),
        h: json_num(obj.get("h")).unwrap_or(0.0).max(0.0),
        dx: json_num(obj.get("dx")).unwrap_or(0.0),
        dy: json_num(obj.get("dy")).unwrap_or(0.0),
        points,
        color,
        status,
        reply: obj
            .get("reply")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(MAX_TEXT)
            .collect(),
        created_at,
        updated_at,
    })
}
