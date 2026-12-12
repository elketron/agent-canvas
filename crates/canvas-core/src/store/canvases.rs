//! Canvas CRUD, workspace filtering, symmetric links, and connected-graph traversal.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::Map;

use super::{CanvasStore, now_rfc3339, opt_str, sanitize_dock_layout};
use crate::error::{Error, Result};
use crate::model::{
    BoardEntry, Canvas, CanvasMode, CanvasSummary, Flow, FlowStep, SessionInfo,
};
use crate::store::dto::CanvasPatch;
use crate::values::CanvasSlug;

impl CanvasStore {
    /// Look up a canvas without auto-creating `"main"`.
    #[must_use]
    pub fn peek_canvas(&self, id: &str) -> Option<&Canvas> {
        self.canvases.get(id)
    }

    /// Return every canvas matching `session` (`None` = default workspace, `Some("*")` = all,
    /// `Some("")` = default workspace, `Some(s)` = session `s`), newest first.
    #[must_use]
    pub fn list_canvases(&self, session: Option<&str>) -> Vec<CanvasSummary> {
        let all = session == Some("*");
        let want = session.and_then(|s| (!s.is_empty()).then_some(s));
        let mut out: Vec<CanvasSummary> = self
            .canvases
            .values()
            .filter(|c| all || c.session.as_deref() == want)
            .map(|c| CanvasSummary {
                id: c.id.clone(),
                name: c.name.clone(),
                mode: c.mode(),
                session: c.session.clone(),
                parent_canvas_id: c.parent_canvas_id.clone(),
                links: c.links.clone().unwrap_or_default(),
                nodes: c.nodes.len(),
                updated_at: c.updated_at.clone(),
            })
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }

    /// Workspaces in use and how many canvases each holds.
    #[must_use]
    pub fn list_sessions(&self) -> Vec<SessionInfo> {
        let mut counts: HashMap<Option<String>, usize> = HashMap::new();
        for c in self.canvases.values() {
            *counts.entry(c.session.clone()).or_insert(0) += 1;
        }
        let mut out: Vec<SessionInfo> = counts
            .into_iter()
            .map(|(id, canvases)| SessionInfo { id, canvases })
            .collect();
        out.sort_by(|a, b| {
            a.id.as_deref()
                .unwrap_or("")
                .cmp(b.id.as_deref().unwrap_or(""))
        });
        out
    }

    /// Flat index of every node across canvases of a workspace (or `*` for all).
    #[must_use]
    pub fn list_boards(&self, session: Option<&str>) -> Vec<BoardEntry> {
        let all = session == Some("*");
        let want = session.and_then(|s| (!s.is_empty()).then_some(s));
        self.canvases
            .values()
            .filter(|c| all || c.session.as_deref() == want)
            .flat_map(|c| {
                c.nodes.iter().map(|n| BoardEntry {
                    canvas_id: c.id.clone(),
                    canvas_name: c.name.clone(),
                    id: n.id.clone(),
                    title: n.title.clone(),
                    kind: n.kind,
                })
            })
            .collect()
    }

    /// Fetch a canvas by id, auto-creating `"main"` if requested and missing.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist (other than `"main"`).
    pub fn get_canvas(&mut self, id: &str) -> Result<&Canvas> {
        if !self.canvases.contains_key(id) {
            if id == "main" {
                self.create_canvas("main", CanvasMode::Board, None, None)?;
            } else {
                return Err(Error::not_found(format!("canvas \"{id}\" not found")));
            }
        }
        self.canvases
            .get(id)
            .ok_or_else(|| Error::not_found(format!("canvas \"{id}\" not found")))
    }

    /// Return the `"main"` canvas of a workspace, creating it on first use.
    ///
    /// # Errors
    ///
    /// When persisting a newly created `"main"` canvas fails.
    pub fn default_canvas(&mut self, session: Option<&str>) -> Result<Canvas> {
        let sess = opt_str(session);
        if let Some(existing) = self
            .canvases
            .values()
            .find(|c| c.session.as_deref() == sess.as_deref() && c.name.eq_ignore_ascii_case("main"))
        {
            return Ok(existing.clone());
        }
        self.create_canvas("main", CanvasMode::Board, None, sess.as_deref())
    }

    /// Create a new canvas with a unique slug id (never `"default"`).
    ///
    /// # Errors
    ///
    /// When persisting to disk fails.
    pub fn create_canvas(
        &mut self,
        name: &str,
        mode: CanvasMode,
        parent_canvas_id: Option<&str>,
        session: Option<&str>,
    ) -> Result<Canvas> {
        let sess = opt_str(session);
        let base = match &sess {
            Some(s) => format!(
                "{}-{}",
                CanvasSlug::from_text(s).as_str(),
                CanvasSlug::from_text(name).as_str()
            ),
            None => CanvasSlug::from_text(name).into_inner(),
        };
        let mut id = base.clone();
        let mut idx = 2_usize;
        while self.canvases.contains_key(&id) || id == "default" {
            id = format!("{base}-{idx}");
            idx += 1;
        }
        let ts = now_rfc3339();
        let canvas = Canvas {
            id: id.clone(),
            name: name.to_owned(),
            mode: Some(mode),
            session: sess,
            layout: None,
            parent_canvas_id: opt_str(parent_canvas_id),
            flows: None,
            annotations: None,
            annotation_batches: None,
            uml: None,
            links: Some(Vec::new()),
            shared: None,
            shared_rev: None,
            created_at: ts.clone(),
            updated_at: ts,
            nodes: Vec::new(),
            edges: Vec::new(),
            extra: Map::new(),
        };
        self.save_canvas(&canvas)?;
        self.canvases.insert(id, canvas.clone());
        Ok(canvas)
    }

    /// Update canvas metadata, mode, dock layout, parent link, or flows.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist, or IO errors on persist.
    pub fn update_canvas(&mut self, id: &str, patch: CanvasPatch) -> Result<Canvas> {
        let _ = self.get_canvas(id)?;
        let mut canvas = self
            .canvases
            .get(id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{id}\" not found")))?;

        if let Some(name) = patch.name.and_then(|n| opt_str(Some(&n))) {
            canvas.name = name;
        }
        if let Some(mode) = patch.mode {
            canvas.mode = Some(mode);
        }
        if let Some(layout_opt) = patch.layout {
            match layout_opt {
                None => canvas.layout = None,
                Some(raw_layout) => {
                    let valid_ids: HashSet<String> =
                        canvas.nodes.iter().map(|n| n.id.clone()).collect();
                    canvas.layout = Some(sanitize_dock_layout(&raw_layout, &|nid| {
                        valid_ids.contains(nid).then(|| nid.to_owned())
                    }));
                }
            }
        }
        if let Some(parent_opt) = patch.parent_canvas_id {
            canvas.parent_canvas_id = parent_opt.and_then(|s| opt_str(Some(&s)));
        }
        if let Some(flows) = patch.flows {
            canvas.flows = Some(
                flows
                    .into_iter()
                    .map(|f| Flow {
                        id: f
                            .id
                            .and_then(|id| opt_str(Some(&id)))
                            .unwrap_or_else(|| CanvasSlug::from_text(&f.name).into_inner()),
                        name: f.name,
                        steps: f
                            .steps
                            .into_iter()
                            .map(|s| FlowStep {
                                node_id: s.node_id,
                                caption: s.caption,
                                edges: s.edges,
                            })
                            .collect(),
                    })
                    .collect(),
            );
        }

        canvas.updated_at = now_rfc3339();
        self.save_canvas(&canvas)?;
        self.canvases.insert(id.to_owned(), canvas.clone());
        Ok(canvas)
    }

    /// Delete a canvas and remove symmetric links from other canvases. Returns affected canvas ids.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if the canvas does not exist.
    pub fn delete_canvas(&mut self, id: &str) -> Result<Vec<String>> {
        if self.canvases.remove(id).is_none() {
            return Err(Error::not_found(format!("canvas \"{id}\" not found")));
        }
        let path = self.canvas_path(id);
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| Error::io(&path, e))?;
        }

        let mut affected = Vec::new();
        let other_ids: Vec<String> = self
            .canvases
            .iter()
            .filter(|(_, c)| {
                c.links
                    .as_ref()
                    .is_some_and(|l| l.iter().any(|x| x == id))
            })
            .map(|(cid, _)| cid.clone())
            .collect();

        for cid in other_ids {
            if let Some(other) = self.canvases.get_mut(&cid) {
                if let Some(links) = &mut other.links {
                    links.retain(|x| x != id);
                    if links.is_empty() {
                        other.links = None;
                    }
                }
                other.updated_at = now_rfc3339();
                let snapshot = other.clone();
                self.save_canvas(&snapshot)?;
                affected.push(cid);
            }
        }

        Ok(affected)
    }

    /// Link or unlink two canvases symmetrically.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] if `a == b`, or [`Error::NotFound`] if either is missing.
    pub fn link_canvases(&mut self, a: &str, b: &str, on: bool) -> Result<(Canvas, Canvas)> {
        if a == b {
            return Err(Error::bad_request("a canvas cannot link to itself"));
        }
        let _ = self.get_canvas(a)?;
        let _ = self.get_canvas(b)?;
        let first_id = self
            .canvases
            .get(a)
            .map(|c| c.id.clone())
            .ok_or_else(|| Error::not_found(format!("canvas \"{a}\" not found")))?;
        let second_id = self
            .canvases
            .get(b)
            .map(|c| c.id.clone())
            .ok_or_else(|| Error::not_found(format!("canvas \"{b}\" not found")))?;

        let existing: HashSet<String> = self.canvases.keys().cloned().collect();
        let apply = |canvas: &mut Canvas, target: &str| {
            let mut list: Vec<String> = canvas.links.take().unwrap_or_default();
            if on {
                if !list.iter().any(|x| x == target) {
                    list.push(target.to_owned());
                }
            } else {
                list.retain(|x| x != target);
            }
            let mut seen = HashSet::new();
            list.retain(|id| id != &canvas.id && existing.contains(id) && seen.insert(id.clone()));
            canvas.links = if list.is_empty() { None } else { Some(list) };
            canvas.updated_at = now_rfc3339();
        };

        let mut ca = self
            .canvases
            .get(&first_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{first_id}\" not found")))?;
        let mut cb = self
            .canvases
            .get(&second_id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("canvas \"{second_id}\" not found")))?;
        apply(&mut ca, &second_id);
        apply(&mut cb, &first_id);

        self.save_canvas(&ca)?;
        self.save_canvas(&cb)?;
        self.canvases.insert(first_id, ca.clone());
        self.canvases.insert(second_id, cb.clone());
        Ok((ca, cb))
    }

    /// Collect the canvases belonging to `root_ids`: drill-down `subCanvasId` and child
    /// `parentCanvasId` recursively, plus symmetric `links` when `include_links` is true.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if any root id does not exist.
    pub fn connected_canvases(
        &mut self,
        root_ids: &[String],
        include_links: bool,
    ) -> Result<Vec<Canvas>> {
        let mut queue = VecDeque::new();
        for id in root_ids {
            let c = self.get_canvas(id)?;
            queue.push_back(c.id.clone());
        }
        let mut visited = HashSet::new();
        let mut out = Vec::new();
        while let Some(id) = queue.pop_front() {
            if !visited.insert(id.clone()) {
                continue;
            }
            let Some(canvas) = self.canvases.get(&id) else {
                continue;
            };
            out.push(canvas.clone());
            for node in &canvas.nodes {
                if let Some(sub) = &node.sub_canvas_id
                    && self.canvases.contains_key(sub)
                {
                    queue.push_back(sub.clone());
                }
            }
            for other in self.canvases.values() {
                if other.parent_canvas_id.as_deref() == Some(id.as_str()) {
                    queue.push_back(other.id.clone());
                }
            }
            if include_links && let Some(links) = &canvas.links {
                for link in links {
                    if self.canvases.contains_key(link) {
                        queue.push_back(link.clone());
                    }
                }
            }
        }
        Ok(out)
    }
}
