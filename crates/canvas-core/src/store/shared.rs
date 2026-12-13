//! Per-node live app state (`canvas.state`) and canvas-wide shared state (`canvas.shared`).

use serde_json::{Map, Value};

use super::{CanvasStore, MAX_SHARED_BYTES, MAX_SHARED_KEYS, now_rfc3339};
use crate::error::{Error, Result};
use crate::model::{Canvas, Node, NodeKind, SharedChange};
use crate::values::{AppStateValue, SharedKey};

impl CanvasStore {
    /// Replace or clear (`Value::Null`) an `html` node's live app state without bumping `rev` or `history`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`], [`Error::BadRequest`], or [`Error::PayloadTooLarge`].
    pub fn set_node_state(&mut self, node_id: &str, state: Option<Value>) -> Result<(Canvas, Node)> {
        let (canvas_id, existing) = self.find_node(node_id)?;
        if !matches!(existing.kind, NodeKind::Html | NodeKind::Ui) {
            return Err(Error::bad_request(format!(
                "node \"{node_id}\" is a {}, not an interactive ui/html app",
                existing.kind.label()
            )));
        }
        let next_state = match state {
            None => None,
            Some(v) if v.is_null() => None,
            Some(v) => Some(AppStateValue::parse(&v)?.into_inner()),
        };

        let mut canvas = self
            .canvases
            .get(&canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let idx = canvas
            .nodes
            .iter()
            .position(|n| n.id == node_id)
            .ok_or_else(|| Error::not_found(format!("node \"{node_id}\" not found")))?;

        let ts = now_rfc3339();
        canvas.nodes[idx].state = next_state;
        canvas.nodes[idx].updated_at.clone_from(&ts);
        let updated_node = canvas.nodes[idx].clone();
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, updated_node))
    }

    /// Read a canvas's shared state `(rev, values)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn get_shared(&mut self, canvas_id: &str) -> Result<(u64, Map<String, Value>)> {
        let c = self.get_canvas(canvas_id)?;
        Ok((
            c.shared_rev.unwrap_or(0),
            c.shared.clone().unwrap_or_default(),
        ))
    }

    /// Write keys to a canvas's shared state. `Value::Null` removes a key. Bumps `shared_rev` only
    /// when at least one key changed or was deleted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`], [`Error::BadRequest`], or [`Error::PayloadTooLarge`].
    pub fn set_shared(
        &mut self,
        canvas_id: &str,
        values: &Value,
        replace: bool,
    ) -> Result<(Canvas, SharedChange)> {
        let _ = self.get_canvas(canvas_id)?;
        let Some(patch_obj) = values.as_object() else {
            return Err(Error::bad_request(
                "shared state values must be an object of key → value (null removes a key)",
            ));
        };

        let mut patch = Map::new();
        for (k, v) in patch_obj {
            patch.insert(SharedKey::parse(k)?.into_inner(), v.clone());
        }

        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;

        let current = canvas.shared.clone().unwrap_or_default();
        let mut next = if replace { Map::new() } else { current.clone() };
        for (k, v) in patch {
            if v.is_null() {
                next.remove(&k);
            } else {
                next.insert(k, v);
            }
        }
        let clean = clean_shared(&next)?;

        let mut changed = Map::new();
        let mut deleted = Vec::new();
        for (k, v) in &clean {
            if current.get(k) != Some(v) {
                changed.insert(k.clone(), v.clone());
            }
        }
        for k in current.keys() {
            if !clean.contains_key(k) {
                deleted.push(k.clone());
            }
        }

        if !changed.is_empty() || !deleted.is_empty() {
            let rev = canvas.shared_rev.unwrap_or(0) + 1;
            canvas.shared_rev = Some(rev);
            canvas.shared = if clean.is_empty() { None } else { Some(clean) };
            canvas.updated_at = now_rfc3339();
            self.save_canvas(&canvas)?;
            self.canvases.insert(canvas.id.clone(), canvas.clone());
        }

        let rev = canvas.shared_rev.unwrap_or(0);
        Ok((
            canvas,
            SharedChange {
                rev,
                values: changed,
                deleted,
            },
        ))
    }
}

pub(crate) fn clean_shared(entries: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for (k, v) in entries {
        if v.is_null() {
            continue;
        }
        out.insert(
            SharedKey::parse(k)?.into_inner(),
            AppStateValue::parse(v)?.into_inner(),
        );
    }
    if out.len() > MAX_SHARED_KEYS {
        return Err(Error::payload_too_large(format!(
            "shared state has {} keys, limit is {MAX_SHARED_KEYS}",
            out.len()
        )));
    }
    let bytes = serde_json::to_string(&out)
        .map_err(|_| Error::bad_request("shared state must be JSON-serialisable"))?
        .len();
    if bytes > MAX_SHARED_BYTES {
        return Err(Error::payload_too_large(format!(
            "shared state is {} KB, limit is {} KB",
            (bytes + 512) / 1024,
            MAX_SHARED_BYTES / 1024
        )));
    }
    Ok(out)
}
