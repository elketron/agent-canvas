//! Atomic snapshot import with fresh ids and reference remapping.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::annotations::clean_annotation_value;
use super::shared::clean_shared;
use super::uml::clean_uml;
use super::{
    CanvasStore, MAX_BATCHES, MAX_HISTORY, MAX_TEXT, PreparedImport, json_num, now_rfc3339, opt_str,
    parse_mode, parse_node_kind, sanitize_dock_layout, short_id,
};
use crate::error::{Error, Result};
use crate::model::{
    AnnotationBatch, Author, Canvas, DockLayout, Edge, Flow, FlowStep, ImportedCanvas, Node,
    NodeKind, Version,
};
use crate::values::{AppStateValue, CanvasSlug};

impl CanvasStore {
    /// Import snapshots as brand-new canvases with fresh ids, remapping all internal references.
    /// Validates everything before creating any canvas so a rejected batch leaves nothing behind.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] or [`Error::PayloadTooLarge`] on invalid/oversized snapshots.
    #[allow(clippy::too_many_lines)]
    pub fn import_canvas_snapshots(
        &mut self,
        snapshots: &[Value],
        name_prefix: &str,
        session: Option<&str>,
    ) -> Result<Vec<ImportedCanvas>> {
        if snapshots.is_empty() {
            return Err(Error::bad_request("no canvases to import"));
        }

        let mut seen = HashSet::new();
        let mut prepared = Vec::with_capacity(snapshots.len());
        let caller_session = opt_str(session);

        for (idx, raw) in snapshots.iter().enumerate() {
            let Some(obj) = raw.as_object() else {
                return Err(Error::bad_request(format!(
                    "canvas {} is not an object",
                    idx + 1
                )));
            };
            let Some(raw_nodes) = obj.get("nodes").and_then(Value::as_array) else {
                return Err(Error::bad_request(format!(
                    "canvas {} is missing nodes/edges arrays",
                    idx + 1
                )));
            };
            if !obj.get("edges").is_some_and(Value::is_array) {
                return Err(Error::bad_request(format!(
                    "canvas {} is missing nodes/edges arrays",
                    idx + 1
                )));
            }

            let original_id = obj
                .get("id")
                .and_then(Value::as_str)
                .and_then(|s| opt_str(Some(s)))
                .unwrap_or_else(|| format!("import-{}", idx + 1));
            if !seen.insert(original_id.clone()) {
                return Err(Error::bad_request(format!(
                    "duplicate canvas id \"{original_id}\" in bundle"
                )));
            }
            let base_name = obj
                .get("name")
                .and_then(Value::as_str)
                .and_then(|s| opt_str(Some(s)))
                .unwrap_or_else(|| original_id.clone());

            if let Some(shared_obj) = obj.get("shared").and_then(Value::as_object) {
                let _ = clean_shared(shared_obj)?;
            }
            for rn in raw_nodes {
                if let Some(state) = rn.as_object().and_then(|o| o.get("state"))
                    && !state.is_null()
                {
                    let _ = AppStateValue::parse(state)?;
                }
            }

            let mode = parse_mode(obj.get("mode").and_then(Value::as_str));
            let target_session = caller_session
                .clone()
                .or_else(|| opt_str(obj.get("session").and_then(Value::as_str)));

            prepared.push(PreparedImport {
                original_id,
                obj,
                name: if name_prefix.is_empty() {
                    base_name
                } else {
                    format!("{name_prefix}{base_name}")
                },
                mode,
                session: target_session,
            });
        }

        // Pass 1: allocate fresh canvas ids without overwriting anything.
        let mut id_map: HashMap<String, String> = HashMap::new();
        let mut shells: Vec<(PreparedImport<'_>, Canvas)> = Vec::with_capacity(prepared.len());
        for p in prepared {
            let canvas = self.create_canvas(&p.name, p.mode, None, p.session.as_deref())?;
            id_map.insert(p.original_id.clone(), canvas.id.clone());
            shells.push((p, canvas));
        }

        let mut used_node_ids: HashSet<String> = self
            .canvases
            .values()
            .flat_map(|c| c.nodes.iter().map(|n| n.id.clone()))
            .collect();
        let mut used_edge_ids: HashSet<String> = self
            .canvases
            .values()
            .flat_map(|c| c.edges.iter().map(|e| e.id.clone()))
            .collect();

        let mut next_node_id = || {
            let mut id = short_id();
            while !used_node_ids.insert(id.clone()) {
                id = short_id();
            }
            id
        };
        let mut next_edge_id = || {
            let mut id = format!("e-{}", short_id());
            while !used_edge_ids.insert(id.clone()) {
                id = format!("e-{}", short_id());
            }
            id
        };

        let mut out = Vec::with_capacity(shells.len());

        // Pass 2: rebuild nodes, edges, flows, UML, annotations, shared state, layout, links.
        for (p, mut canvas) in shells {
            let obj = p.obj;
            let raw_nodes = obj
                .get("nodes")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);

            let mut node_id_map = HashMap::new();
            for rn in raw_nodes {
                if let Some(old_id) = rn
                    .as_object()
                    .and_then(|o| o.get("id"))
                    .and_then(Value::as_str)
                    .and_then(|s| opt_str(Some(s)))
                {
                    node_id_map.entry(old_id).or_insert_with(&mut next_node_id);
                }
            }

            let ts_now = now_rfc3339();
            let mut nodes = Vec::new();
            for rn in raw_nodes {
                let Some(ro) = rn.as_object() else { continue };
                let Some(old_id) = ro
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|s| opt_str(Some(s)))
                else {
                    continue;
                };
                let Some(new_id) = node_id_map.get(&old_id).cloned() else {
                    continue;
                };
                let kind = parse_node_kind(ro.get("type").and_then(Value::as_str));
                let (def_w, def_h) = kind.default_size();
                let parent_id = ro
                    .get("parentId")
                    .and_then(Value::as_str)
                    .and_then(|s| opt_str(Some(s)))
                    .filter(|p_id| p_id != &old_id)
                    .and_then(|p_id| node_id_map.get(&p_id).cloned());
                let sub_canvas_id = ro
                    .get("subCanvasId")
                    .and_then(Value::as_str)
                    .and_then(|s| opt_str(Some(s)))
                    .and_then(|s| id_map.get(&s).cloned());
                let state = match ro.get("state") {
                    Some(v) if !v.is_null() => Some(AppStateValue::parse(v)?.into_inner()),
                    _ => None,
                };
                let history: Vec<Version> = ro
                    .get("history")
                    .and_then(Value::as_array)
                    .map_or_default(|arr| {
                        let items: Vec<Version> = arr
                            .iter()
                            .filter_map(|v| {
                                let vo = v.as_object()?;
                                let title = vo.get("title")?.as_str()?.to_owned();
                                let content = vo.get("content")?.as_str()?.to_owned();
                                let at = vo
                                    .get("at")
                                    .and_then(Value::as_str)
                                    .map_or_else(|| ts_now.clone(), str::to_owned);
                                Some(Version { title, content, at })
                            })
                            .collect();
                        let start = items.len().saturating_sub(MAX_HISTORY);
                        items[start..].to_vec()
                    });

                nodes.push(Node {
                    id: new_id,
                    kind,
                    title: ro
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("Imported item")
                        .to_owned(),
                    content: ro
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    subtitle: opt_str(ro.get("subtitle").and_then(Value::as_str)),
                    group: opt_str(ro.get("group").and_then(Value::as_str)),
                    color: opt_str(ro.get("color").and_then(Value::as_str)),
                    meta: opt_str(ro.get("meta").and_then(Value::as_str)),
                    parent_id,
                    collapsed: (kind == NodeKind::Group
                        && ro.get("collapsed").and_then(Value::as_bool) == Some(true))
                    .then_some(true),
                    sub_canvas_id,
                    state,
                    x: json_num(ro.get("x")).unwrap_or(0.0),
                    y: json_num(ro.get("y")).unwrap_or(0.0),
                    w: json_num(ro.get("w")).unwrap_or(def_w).max(80.0),
                    h: json_num(ro.get("h")).unwrap_or(def_h).max(80.0),
                    author: if ro.get("author").and_then(Value::as_str) == Some("user") {
                        Author::User
                    } else {
                        Author::Agent
                    },
                    rev: ro
                        .get("rev")
                        .and_then(Value::as_u64)
                        .map_or(1, |r| r.max(1)),
                    created_at: ro
                        .get("createdAt")
                        .and_then(Value::as_str)
                        .map_or_else(|| ts_now.clone(), str::to_owned),
                    updated_at: ro
                        .get("updatedAt")
                        .and_then(Value::as_str)
                        .map_or_else(|| ts_now.clone(), str::to_owned),
                    history,
                    extra: Map::new(),
                });
            }

            let mut edge_id_map = HashMap::new();
            let mut edges = Vec::new();
            if let Some(raw_edges) = obj.get("edges").and_then(Value::as_array) {
                for re in raw_edges {
                    let Some(ro) = re.as_object() else { continue };
                    let Some(from) = ro
                        .get("from")
                        .and_then(Value::as_str)
                        .and_then(|s| node_id_map.get(s).cloned())
                    else {
                        continue;
                    };
                    let Some(to) = ro
                        .get("to")
                        .and_then(Value::as_str)
                        .and_then(|s| node_id_map.get(s).cloned())
                    else {
                        continue;
                    };
                    if from == to {
                        continue;
                    }
                    let eid = next_edge_id();
                    if let Some(old_eid) = ro
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|s| opt_str(Some(s)))
                    {
                        edge_id_map.insert(old_eid, eid.clone());
                    }
                    edges.push(Edge {
                        id: eid,
                        from,
                        to,
                        label: opt_str(ro.get("label").and_then(Value::as_str)),
                    });
                }
            }

            let flows: Vec<Flow> = obj
                .get("flows")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|rf| {
                            let fo = rf.as_object()?;
                            let name = fo.get("name")?.as_str()?.to_owned();
                            let raw_steps = fo.get("steps")?.as_array()?;
                            let steps: Vec<FlowStep> = raw_steps
                                .iter()
                                .filter_map(|rs| {
                                    let so = rs.as_object()?;
                                    let old_nid = so.get("nodeId")?.as_str()?;
                                    let node_id = node_id_map.get(old_nid)?.clone();
                                    let mapped_edges: Option<Vec<String>> =
                                        so.get("edges").and_then(Value::as_array).map(|earr| {
                                            earr.iter()
                                                .filter_map(|e| {
                                                    e.as_str()
                                                        .and_then(|eid| edge_id_map.get(eid).cloned())
                                                })
                                                .collect()
                                        });
                                    Some(FlowStep {
                                        node_id,
                                        caption: so
                                            .get("caption")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_owned(),
                                        edges: mapped_edges.filter(|v| !v.is_empty()),
                                    })
                                })
                                .collect();
                            Some(Flow {
                                id: opt_str(fo.get("id").and_then(Value::as_str))
                                    .unwrap_or_else(|| CanvasSlug::from_text(&name).into_inner()),
                                name,
                                steps,
                            })
                        })
                        .collect()
                });

            let mut link_seen = HashSet::new();
            let links: Vec<String> = obj
                .get("links")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().and_then(|s| id_map.get(s)))
                        .filter(|id| *id != &canvas.id && link_seen.insert((*id).clone()))
                        .cloned()
                        .collect()
                });

            let mut ann_id_map = HashMap::new();
            let mut annotations = Vec::new();
            if let Some(raw_anns) = obj.get("annotations").and_then(Value::as_array) {
                for ra in raw_anns {
                    let Some(mut cleaned) =
                        clean_annotation_value(ra, Some(&|old| node_id_map.get(old).cloned()))
                    else {
                        continue;
                    };
                    let fresh = format!("a-{}", short_id());
                    if let Some(old_id) = ra
                        .as_object()
                        .and_then(|o| o.get("id"))
                        .and_then(Value::as_str)
                        .and_then(|s| opt_str(Some(s)))
                    {
                        ann_id_map.insert(old_id, fresh.clone());
                    }
                    cleaned.id = fresh;
                    annotations.push(cleaned);
                }
            }
            let batches: Vec<AnnotationBatch> = obj
                .get("annotationBatches")
                .and_then(Value::as_array)
                .map_or_default(|arr| {
                    let mut list: Vec<AnnotationBatch> = arr
                        .iter()
                        .filter_map(|rb| {
                            let bo = rb.as_object()?;
                            let ids: Vec<String> = bo
                                .get("annotationIds")
                                .and_then(Value::as_array)?
                                .iter()
                                .filter_map(|v| v.as_str().and_then(|id| ann_id_map.get(id).cloned()))
                                .collect();
                            if ids.is_empty() {
                                return None;
                            }
                            let msg: String = bo
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .chars()
                                .take(MAX_TEXT)
                                .collect();
                            Some(AnnotationBatch {
                                id: format!("b-{}", short_id()),
                                annotation_ids: ids,
                                message: msg,
                                at: bo
                                    .get("at")
                                    .and_then(Value::as_str)
                                    .map_or_else(|| ts_now.clone(), str::to_owned),
                            })
                        })
                        .collect();
                    if list.len() > MAX_BATCHES {
                        list = list.split_off(list.len() - MAX_BATCHES);
                    }
                    list
                });

            canvas.nodes = nodes;
            canvas.edges = edges;
            canvas.flows = (!flows.is_empty()).then_some(flows);
            if let Some(raw_uml) = obj.get("uml") {
                let uml = clean_uml(raw_uml);
                if !uml.classes.is_empty() || !uml.states.is_empty() || !uml.sequences.is_empty() {
                    canvas.uml = Some(uml);
                }
            }
            canvas.annotations = (!annotations.is_empty()).then_some(annotations);
            canvas.annotation_batches = (!batches.is_empty()).then_some(batches);
            canvas.links = (!links.is_empty()).then_some(links);

            if let Some(shared_obj) = obj.get("shared").and_then(Value::as_object) {
                let cleaned = clean_shared(shared_obj)?;
                if !cleaned.is_empty() {
                    canvas.shared = Some(cleaned);
                    canvas.shared_rev = Some(1);
                }
            }

            if let Some(raw_layout) = obj
                .get("layout")
                .and_then(|v| serde_json::from_value::<DockLayout>(v.clone()).ok())
            {
                let remapped = sanitize_dock_layout(&raw_layout, &|old| {
                    node_id_map.get(old).cloned()
                });
                canvas.layout = (remapped.root.is_some()
                    || remapped.minimized.as_ref().is_some_and(|m| !m.is_empty()))
                .then_some(remapped);
            }

            canvas.parent_canvas_id = obj
                .get("parentCanvasId")
                .and_then(Value::as_str)
                .and_then(|s| id_map.get(s))
                .filter(|pid| *pid != &canvas.id)
                .cloned();

            if let Some(created_at) = obj.get("createdAt").and_then(Value::as_str) {
                created_at.clone_into(&mut canvas.created_at);
            }
            canvas.updated_at = now_rfc3339();

            self.save_canvas(&canvas)?;
            self.canvases.insert(canvas.id.clone(), canvas.clone());
            out.push(ImportedCanvas {
                original_id: p.original_id,
                id: canvas.id,
                name: canvas.name,
            });
        }

        Ok(out)
    }
}
