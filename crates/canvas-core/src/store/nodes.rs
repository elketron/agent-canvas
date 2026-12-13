//! Node and edge CRUD, auto-placement, version history, and in-memory delete/restore undo.

use std::collections::HashSet;

use serde_json::Map;

use super::dto::{AddNodeInput, NodeMove, NodePatch};
use super::{
    CanvasStore, DeletedNode, MAX_DELETED, MAX_HISTORY, auto_place, finite_round, now_rfc3339,
    opt_str, sanitize_dock_layout, short_id,
};
use crate::error::{Error, Result};
use crate::model::{Canvas, Edge, Node, NodeKind, Version};
use crate::values::AppStateValue;

impl CanvasStore {
    /// Find a node across all canvases and return `(canvas_id, node)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the node does not exist.
    pub fn find_node(&self, node_id: &str) -> Result<(String, Node)> {
        for canvas in self.canvases.values() {
            if let Some(node) = canvas.nodes.iter().find(|n| n.id == node_id) {
                return Ok((canvas.id.clone(), node.clone()));
            }
        }
        Err(Error::not_found(format!("node \"{node_id}\" not found")))
    }

    /// Add a node to `canvas_id` (auto-creating `"main"` if `canvas_id == "main"`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`], [`Error::NotFound`], or [`Error::PayloadTooLarge`].
    #[allow(clippy::too_many_lines)]
    pub fn add_node(&mut self, canvas_id: &str, input: AddNodeInput) -> Result<Node> {
        let Some(kind) = input.kind else {
            return Err(Error::bad_request("type is required"));
        };
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;

        let (def_w, def_h) = kind.default_size();
        let child_ids: Vec<String> = if kind == NodeKind::Group {
            input.children.unwrap_or_default()
        } else {
            Vec::new()
        };
        let matching_children: Vec<&Node> = if child_ids.is_empty() {
            Vec::new()
        } else {
            canvas
                .nodes
                .iter()
                .filter(|n| child_ids.contains(&n.id))
                .collect()
        };

        let auto_box = if matching_children.is_empty() {
            None
        } else {
            let (pad_x, pad_top, pad_bottom) = (32.0, 74.0, 32.0);
            let min_x = matching_children
                .iter()
                .map(|n| n.x)
                .fold(f64::INFINITY, f64::min);
            let min_y = matching_children
                .iter()
                .map(|n| n.y)
                .fold(f64::INFINITY, f64::min);
            let max_x = matching_children
                .iter()
                .map(|n| n.x + n.w)
                .fold(f64::NEG_INFINITY, f64::max);
            let max_y = matching_children
                .iter()
                .map(|n| n.y + n.h)
                .fold(f64::NEG_INFINITY, f64::max);
            Some((
                min_x - pad_x,
                min_y - pad_top,
                max_x - min_x + pad_x * 2.0,
                max_y - min_y + pad_top + pad_bottom,
            ))
        };

        let width = finite_round(input.w)
            .or_else(|| auto_box.map(|b| b.2))
            .unwrap_or(def_w);
        let height = finite_round(input.h)
            .or_else(|| auto_box.map(|b| b.3))
            .unwrap_or(def_h);

        let (pos_x, pos_y) = match (finite_round(input.x), finite_round(input.y)) {
            (Some(px), Some(py)) => (px, py),
            _ => match auto_box {
                Some((bx, by, _, _)) => (bx, by),
                None => auto_place(&canvas, width),
            },
        };

        let state = match input.state {
            Some(val) if !val.is_null() => Some(AppStateValue::parse(&val)?.into_inner()),
            _ => None,
        };
        let ts = now_rfc3339();
        let node = Node {
            id: short_id(),
            kind,
            title: input
                .title
                .unwrap_or_else(|| kind.default_title().to_owned()),
            content: input.content.unwrap_or_default(),
            subtitle: opt_str(input.subtitle.as_deref()),
            group: opt_str(input.group.as_deref()),
            color: opt_str(input.color.as_deref()),
            meta: opt_str(input.meta.as_deref()),
            parent_id: opt_str(input.parent_id.as_deref()),
            collapsed: (kind == NodeKind::Group && input.collapsed == Some(true)).then_some(true),
            sub_canvas_id: opt_str(input.sub_canvas_id.as_deref()),
            state,
            x: pos_x,
            y: pos_y,
            w: width,
            h: height,
            author: input.author.unwrap_or_default(),
            rev: 1,
            created_at: ts.clone(),
            updated_at: ts.clone(),
            history: Vec::new(),
            extra: Map::new(),
        };

        if kind == NodeKind::Group {
            canvas.nodes.insert(0, node.clone());
        } else {
            canvas.nodes.push(node.clone());
        }

        if !child_ids.is_empty() {
            for ch in &mut canvas.nodes {
                if ch.id != node.id && child_ids.contains(&ch.id) {
                    ch.parent_id = Some(node.id.clone());
                    ch.updated_at.clone_from(&ts);
                }
            }
        }

        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas);
        Ok(node)
    }

    /// Update an existing node by id, keeping up to [`MAX_HISTORY`] versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`], [`Error::BadRequest`], or [`Error::PayloadTooLarge`].
    #[allow(clippy::too_many_lines)]
    pub fn update_node(&mut self, node_id: &str, patch: NodePatch) -> Result<(Canvas, Node)> {
        let (canvas_id, _) = self.find_node(node_id)?;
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

        let node_id_owned = canvas.nodes[idx].id.clone();
        let node_kind = canvas.nodes[idx].kind;

        let mut meta_changed = false;
        {
            let node = &mut canvas.nodes[idx];
            if let Some(sub) = patch.subtitle {
                let next = opt_str(Some(&sub));
                if next != node.subtitle {
                    node.subtitle = next;
                    meta_changed = true;
                }
            }
            if let Some(group) = patch.group {
                let next = opt_str(Some(&group));
                if next != node.group {
                    node.group = next;
                    meta_changed = true;
                }
            }
            if let Some(color) = patch.color {
                let next = opt_str(Some(&color));
                if next != node.color {
                    node.color = next;
                    meta_changed = true;
                }
            }
            if let Some(meta) = patch.meta {
                let next = opt_str(Some(&meta));
                if next != node.meta {
                    node.meta = next;
                    meta_changed = true;
                }
            }
            if let Some(parent_id) = patch.parent_id {
                let next = opt_str(Some(&parent_id)).filter(|p| p != &node_id_owned);
                if next != node.parent_id {
                    node.parent_id = next;
                    meta_changed = true;
                }
            }
            if let Some(sub_canvas_id) = patch.sub_canvas_id {
                let next = opt_str(Some(&sub_canvas_id));
                if next != node.sub_canvas_id {
                    node.sub_canvas_id = next;
                    meta_changed = true;
                }
            }
            if let Some(collapsed) = patch.collapsed
                && collapsed != node.collapsed.unwrap_or(false)
            {
                node.collapsed = collapsed.then_some(true);
                meta_changed = true;
            }
        }

        if node_kind == NodeKind::Group
            && let Some(children) = patch.children
        {
            let wanted: HashSet<String> = children.into_iter().collect();
            for n in &mut canvas.nodes {
                if n.id == node_id_owned {
                    continue;
                }
                if wanted.contains(&n.id) {
                    n.parent_id = Some(node_id_owned.clone());
                } else if n.parent_id.as_deref() == Some(&node_id_owned) {
                    n.parent_id = None;
                }
            }
        }

        let ts = now_rfc3339();
        {
            let node = &mut canvas.nodes[idx];
            let next_title = patch.title.unwrap_or_else(|| node.title.clone());
            let next_content = patch.content.unwrap_or_else(|| node.content.clone());
            if next_title != node.title || next_content != node.content {
                node.history.push(Version {
                    title: node.title.clone(),
                    content: node.content.clone(),
                    at: node.updated_at.clone(),
                });
                if node.history.len() > MAX_HISTORY {
                    let excess = node.history.len() - MAX_HISTORY;
                    node.history.drain(..excess);
                }
                node.title = next_title;
                node.content = next_content;
                node.rev += 1;
            } else if meta_changed {
                node.rev += 1;
            }

            if let Some(x) = finite_round(patch.x) {
                node.x = x;
            }
            if let Some(y) = finite_round(patch.y) {
                node.y = y;
            }
            if let Some(w) = finite_round(patch.w) {
                node.w = w.max(80.0);
            }
            if let Some(h) = finite_round(patch.h) {
                node.h = h.max(80.0);
            }
            if let Some(state) = patch.state {
                if state.is_null() {
                    node.state = None;
                } else {
                    node.state = Some(AppStateValue::parse(&state)?.into_inner());
                }
            }
            node.updated_at.clone_from(&ts);
        }

        let updated_node = canvas.nodes[idx].clone();
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, updated_node))
    }

    /// Move or resize multiple nodes on a canvas in one batch.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn move_nodes(&mut self, canvas_id: &str, moves: &[NodeMove]) -> Result<Canvas> {
        let _ = self.get_canvas(canvas_id)?;
        let mut canvas = self
            .canvases
            .get(canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;
        let ts = now_rfc3339();
        for mv in moves {
            if let Some(node) = canvas.nodes.iter_mut().find(|n| n.id == mv.id) {
                if let Some(x) = finite_round(mv.x) {
                    node.x = x;
                }
                if let Some(y) = finite_round(mv.y) {
                    node.y = y;
                }
                if let Some(w) = finite_round(mv.w) {
                    node.w = w.max(80.0);
                }
                if let Some(h) = finite_round(mv.h) {
                    node.h = h.max(80.0);
                }
                node.updated_at.clone_from(&ts);
            }
        }
        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok(canvas)
    }

    /// Delete a node (and its edges), remembering it in the in-memory undo buffer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the node does not exist.
    pub fn delete_node(&mut self, node_id: &str) -> Result<Canvas> {
        let (canvas_id, _) = self.find_node(node_id)?;
        let mut canvas = self
            .canvases
            .get(&canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{canvas_id}\" not found")))?;

        let index = canvas
            .nodes
            .iter()
            .position(|n| n.id == node_id)
            .ok_or_else(|| Error::not_found(format!("node \"{node_id}\" not found")))?;
        let node = canvas.nodes.remove(index);
        let edges: Vec<Edge> = canvas
            .edges
            .iter()
            .filter(|e| e.from == node_id || e.to == node_id)
            .cloned()
            .collect();
        let children: Vec<String> = canvas
            .nodes
            .iter()
            .filter(|n| n.parent_id.as_deref() == Some(node_id))
            .map(|n| n.id.clone())
            .collect();

        for n in &mut canvas.nodes {
            if n.parent_id.as_deref() == Some(node_id) {
                n.parent_id = None;
            }
        }
        canvas.edges.retain(|e| e.from != node_id && e.to != node_id);

        if let Some(anns) = &mut canvas.annotations {
            for ann in anns {
                if ann.node_id.as_deref() == Some(node_id) {
                    ann.ax = node.x + ann.x;
                    ann.ay = node.y + ann.y;
                    ann.node_id = None;
                }
            }
        }

        if let Some(layout) = &canvas.layout {
            let valid_ids: HashSet<String> = canvas.nodes.iter().map(|n| n.id.clone()).collect();
            canvas.layout = Some(sanitize_dock_layout(layout, &|nid| {
                valid_ids.contains(nid).then(|| nid.to_owned())
            }));
        }

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());

        self.deleted_nodes.retain(|(id, _)| id != node_id);
        self.deleted_nodes.push_back((
            node_id.to_owned(),
            DeletedNode {
                canvas_id: canvas.id.clone(),
                node,
                index,
                edges,
                children,
            },
        ));
        while self.deleted_nodes.len() > MAX_DELETED {
            self.deleted_nodes.pop_front();
        }

        Ok(canvas)
    }

    /// Re-insert a previously deleted node with the same id, edges, and group membership.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::Conflict`].
    pub fn restore_node(&mut self, node_id: &str) -> Result<(Canvas, Node)> {
        let pos = self
            .deleted_nodes
            .iter()
            .position(|(id, _)| id == node_id)
            .ok_or_else(|| {
                Error::not_found(format!("node \"{node_id}\" is not in the undo history"))
            })?;
        let (_, rec) = self.deleted_nodes.remove(pos).ok_or_else(|| {
            Error::not_found(format!("node \"{node_id}\" is not in the undo history"))
        })?;

        let _ = self.get_canvas(&rec.canvas_id)?;
        let mut canvas = self
            .canvases
            .get(&rec.canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{}\" not found", rec.canvas_id)))?;
        if canvas.nodes.iter().any(|n| n.id == node_id) {
            return Err(Error::conflict(format!("node \"{node_id}\" already exists")));
        }

        let ts = now_rfc3339();
        let mut node = rec.node;
        node.updated_at.clone_from(&ts);
        let insert_at = rec.index.min(canvas.nodes.len());
        canvas.nodes.insert(insert_at, node.clone());

        for cid in &rec.children {
            if let Some(child) = canvas.nodes.iter_mut().find(|n| &n.id == cid)
                && child.parent_id.is_none()
            {
                child.parent_id = Some(node_id.to_owned());
            }
        }

        let ids: HashSet<String> = canvas.nodes.iter().map(|n| n.id.clone()).collect();
        for edge in rec.edges {
            if !ids.contains(&edge.from) || !ids.contains(&edge.to) {
                continue;
            }
            if canvas.edges.iter().any(|e| e.id == edge.id) {
                continue;
            }
            canvas.edges.push(edge);
        }

        canvas.updated_at = ts;
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, node))
    }

    /// Connect two nodes on the same canvas with an arrow.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::BadRequest`] if the nodes are on different canvases.
    pub fn add_edge(
        &mut self,
        from: &str,
        to: &str,
        label: Option<&str>,
    ) -> Result<(Canvas, Edge)> {
        let (from_canvas_id, _) = self.find_node(from)?;
        let (to_canvas_id, _) = self.find_node(to)?;
        if from_canvas_id != to_canvas_id {
            return Err(Error::bad_request("nodes are on different canvases"));
        }

        let mut canvas = self
            .canvases
            .get(&from_canvas_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{from_canvas_id}\" not found")))?;
        let edge = Edge {
            id: format!("e-{}", short_id()),
            from: from.to_owned(),
            to: to.to_owned(),
            label: opt_str(label),
        };
        canvas.edges.push(edge.clone());
        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok((canvas, edge))
    }

    /// Remove an edge by id.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the edge does not exist.
    pub fn delete_edge(&mut self, edge_id: &str) -> Result<Canvas> {
        let target_cid = self
            .canvases
            .values()
            .find(|c| c.edges.iter().any(|e| e.id == edge_id))
            .map(|c| c.id.clone())
            .ok_or_else(|| Error::not_found(format!("edge \"{edge_id}\" not found")))?;

        let mut canvas = self
            .canvases
            .get(&target_cid)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{target_cid}\" not found")))?;
        canvas.edges.retain(|e| e.id != edge_id);
        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(canvas.id.clone(), canvas.clone());
        Ok(canvas)
    }
}
