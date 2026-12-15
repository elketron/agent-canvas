//! Where canvases live and how they are read and updated.
//!
//! One JSON file per canvas in `data/canvases/`. The read-only [`CanvasSource`] trait stays
//! storage-agnostic so an HTTP/WS client source can back remote or WASM views; [`CanvasStore`]
//! provides the full mutable file-backed store used by `canvas-server`.

mod annotations;
mod canvases;
pub mod dto;
pub mod fs_source;
mod import;
mod nodes;
mod shared;
pub mod source;
mod uml;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::model::{
    Canvas, CanvasMode, DockDirection, DockLayout, DockNode, Edge, Node, NodeKind,
};

pub use dto::{
    AddNodeInput, CanvasPatch, FlowInput, FlowStepInput, NodeMove, NodePatch, UmlMove,
};
pub use fs_source::FsSource;
pub use source::{CanvasSource, parse, read};

pub(super) const MAX_HISTORY: usize = 25;
pub(super) const GAP: f64 = 80.0;
pub(super) const WRAP_X: f64 = 4200.0;
pub(super) const MAX_SHARED_KEYS: usize = 200;
pub(super) const MAX_SHARED_BYTES: usize = 512 * 1024;
pub(super) const MAX_DELETED: usize = 50;
pub(super) const MAX_ANNOTATIONS: usize = 500;
pub(super) const MAX_BATCHES: usize = 20;
pub(super) const MAX_POINTS: usize = 4000;
pub(super) const MAX_TEXT: usize = 4000;

#[derive(Debug, Clone)]
pub(super) struct DeletedNode {
    pub(super) canvas_id: String,
    pub(super) node: Node,
    pub(super) index: usize,
    pub(super) edges: Vec<Edge>,
    pub(super) children: Vec<String>,
}

pub(super) struct PreparedImport<'a> {
    pub(super) original_id: String,
    pub(super) obj: &'a Map<String, Value>,
    pub(super) name: String,
    pub(super) mode: CanvasMode,
    pub(super) session: Option<String>,
}

pub(super) type NodeIdMapper<'a> = &'a dyn Fn(&str) -> Option<String>;

/// File-backed in-memory canvas store (`data/canvases/*.json`).
#[derive(Debug)]
pub struct CanvasStore {
    pub(super) data_dir: PathBuf,
    pub(super) canvases: HashMap<String, Canvas>,
    pub(super) deleted_nodes: VecDeque<(String, DeletedNode)>,
}

impl CanvasStore {
    /// Load all readable canvas JSON files from `data_dir`, creating `data_dir` if missing.
    ///
    /// # Errors
    ///
    /// When `data_dir` cannot be created or read.
    pub fn open(data_dir: impl Into<PathBuf>) -> Result<Self> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir).map_err(|e| Error::io(&data_dir, e))?;

        let mut canvases = HashMap::new();
        for canvas in FsSource::new(&data_dir).canvases()? {
            canvases.insert(canvas.id.clone(), canvas);
        }

        let existing_ids: HashSet<String> = canvases.keys().cloned().collect();
        for canvas in canvases.values_mut() {
            if let Some(links) = &canvas.links {
                let mut seen = HashSet::new();
                let clean: Vec<String> = links
                    .iter()
                    .filter(|id| {
                        *id != &canvas.id && existing_ids.contains(*id) && seen.insert((*id).clone())
                    })
                    .cloned()
                    .collect();
                canvas.links = if clean.is_empty() { None } else { Some(clean) };
            }
        }

        Ok(Self {
            data_dir,
            canvases,
            deleted_nodes: VecDeque::new(),
        })
    }

    /// Directory where canvas JSON files are persisted.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Total number of canvases across all sessions.
    #[must_use]
    pub fn count_all(&self) -> usize {
        self.canvases.len()
    }

    pub(super) fn canvas_path(&self, id: &str) -> PathBuf {
        self.data_dir.join(format!("{id}.json"))
    }

    pub(super) fn save_canvas(&self, canvas: &Canvas) -> Result<()> {
        let path = self.canvas_path(&canvas.id);
        let text = serde_json::to_string_pretty(canvas).map_err(|e| Error::json(&path, e))?;
        std::fs::write(&path, text).map_err(|e| Error::io(&path, e))
    }
}

pub(crate) fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(super) fn short_id() -> String {
    let hex = Uuid::new_v4().simple().to_string();
    hex[..8].to_owned()
}

pub(super) fn opt_str(v: Option<&str>) -> Option<String> {
    v.and_then(|s| (!s.trim().is_empty()).then(|| s.to_owned()))
}

pub(super) fn finite_round(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite()).map(f64::round)
}

pub(super) fn json_num(v: Option<&Value>) -> Option<f64> {
    finite_round(v.and_then(Value::as_f64))
}

pub(super) fn parse_mode(raw: Option<&str>) -> CanvasMode {
    match raw {
        Some("diagram") => CanvasMode::Diagram,
        Some("ui") => CanvasMode::Ui,
        Some("uml") => CanvasMode::Uml,
        _ => CanvasMode::Board,
    }
}

pub(super) fn parse_node_kind(raw: Option<&str>) -> NodeKind {
    match raw {
        Some("html") => NodeKind::Html,
        Some("ui") => NodeKind::Ui,
        Some("diagram") => NodeKind::Diagram,
        Some("card") => NodeKind::Card,
        Some("group") => NodeKind::Group,
        Some("box") => NodeKind::Box,
        _ => NodeKind::Note,
    }
}

pub(super) fn auto_place(canvas: &Canvas, w: f64) -> (f64, f64) {
    let Some(last) = canvas
        .nodes
        .iter()
        .max_by(|a, b| a.created_at.cmp(&b.created_at))
    else {
        return (0.0, 0.0);
    };
    let x = last.x + last.w + GAP;
    if x + w <= WRAP_X {
        return (x, last.y);
    }
    let bottom = canvas
        .nodes
        .iter()
        .map(|n| n.y + n.h)
        .fold(0.0_f64, f64::max);
    (0.0, bottom + GAP * 1.5)
}

pub(super) fn sanitize_dock_layout(raw: &DockLayout, map_id: NodeIdMapper<'_>) -> DockLayout {
    let mut seen = HashSet::new();
    let root = raw
        .root
        .as_ref()
        .and_then(|node| sanitize_dock_node(node, &mut seen, map_id));
    let mut minimized = Vec::new();
    if let Some(list) = &raw.minimized {
        for m in list {
            if let Some(mapped) = map_id(m)
                && seen.insert(mapped.clone())
            {
                minimized.push(mapped);
            }
        }
    }
    if root.is_none() && minimized.is_empty() {
        return DockLayout {
            root: None,
            minimized: None,
        };
    }
    DockLayout {
        root,
        minimized: (!minimized.is_empty()).then_some(minimized),
    }
}

fn sanitize_dock_node(
    raw: &DockNode,
    seen: &mut HashSet<String>,
    map_id: NodeIdMapper<'_>,
) -> Option<DockNode> {
    match raw {
        DockNode::Pane { id, tabs, active } => {
            let mut clean_tabs = Vec::new();
            for t in tabs {
                if let Some(mapped) = map_id(t)
                    && seen.insert(mapped.clone())
                {
                    clean_tabs.push(mapped);
                }
            }
            if clean_tabs.is_empty() {
                return None;
            }
            let clean_active = active
                .as_deref()
                .and_then(map_id)
                .filter(|a| clean_tabs.contains(a))
                .or_else(|| clean_tabs.first().cloned());
            let clean_id = opt_str(Some(id)).unwrap_or_else(|| format!("p-{}", short_id()));
            Some(DockNode::Pane {
                id: clean_id,
                tabs: clean_tabs,
                active: clean_active,
            })
        }
        DockNode::Split {
            dir,
            children,
            sizes,
        } => {
            let mut clean_children = Vec::new();
            let mut clean_sizes = Vec::new();
            for (i, ch) in children.iter().enumerate() {
                if let Some(mapped_ch) = sanitize_dock_node(ch, seen, map_id) {
                    let sz = sizes
                        .get(i)
                        .copied()
                        .filter(|s| s.is_finite() && *s > 0.0)
                        .unwrap_or(1.0);
                    clean_children.push(mapped_ch);
                    clean_sizes.push(sz);
                }
            }
            if clean_children.is_empty() {
                return None;
            }
            if clean_children.len() == 1 {
                return clean_children.into_iter().next();
            }
            let total: f64 = clean_sizes.iter().sum::<f64>().max(f64::EPSILON);
            let norm_sizes: Vec<f64> = clean_sizes
                .into_iter()
                .map(|s| ((s / total) * 100_000.0).round() / 1000.0)
                .collect();
            Some(DockNode::Split {
                dir: match dir {
                    DockDirection::Row => DockDirection::Row,
                    DockDirection::Col => DockDirection::Col,
                },
                children: clean_children,
                sizes: norm_sizes,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AddNodeInput, CanvasStore, NodePatch};
    use crate::model::{Author, CanvasMode, NodeKind};

    #[test]
    fn creates_canvases_with_unique_slugs_and_places_nodes_automatically() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();

        let a = store
            .create_canvas("Store Test", CanvasMode::Board, None, None)
            .unwrap();
        let b = store
            .create_canvas("Store Test", CanvasMode::Board, None, None)
            .unwrap();
        assert_eq!(a.id, "store-test");
        assert_eq!(b.id, "store-test-2");
        assert_ne!(
            store
                .create_canvas("Default", CanvasMode::Board, None, None)
                .unwrap()
                .id,
            "default"
        );

        let first = store
            .add_node(
                &a.id,
                AddNodeInput {
                    kind: Some(NodeKind::Note),
                    content: Some("one".to_owned()),
                    author: Some(Author::User),
                    ..Default::default()
                },
            )
            .unwrap();
        let second = store
            .add_node(
                &a.id,
                AddNodeInput {
                    kind: Some(NodeKind::Note),
                    content: Some("two".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(first.author, Author::User);
        assert!(second.x > first.x);
        assert_eq!(store.get_canvas(&a.id).unwrap().nodes.len(), 2);
    }

    #[test]
    fn keeps_version_history_and_restores_deleted_nodes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();
        let canvas = store
            .create_canvas("Restore Test", CanvasMode::Diagram, None, None)
            .unwrap();
        let a = store
            .add_node(
                &canvas.id,
                AddNodeInput {
                    kind: Some(NodeKind::Card),
                    title: Some("A".to_owned()),
                    content: Some("details".to_owned()),
                    x: Some(10.0),
                    y: Some(20.0),
                    ..Default::default()
                },
            )
            .unwrap();
        let b = store
            .add_node(
                &canvas.id,
                AddNodeInput {
                    kind: Some(NodeKind::Card),
                    title: Some("B".to_owned()),
                    x: Some(400.0),
                    y: Some(20.0),
                    ..Default::default()
                },
            )
            .unwrap();
        let group = store
            .add_node(
                &canvas.id,
                AddNodeInput {
                    kind: Some(NodeKind::Group),
                    title: Some("G".to_owned()),
                    children: Some(vec![a.id.clone(), b.id.clone()]),
                    ..Default::default()
                },
            )
            .unwrap();
        let (_, edge) = store.add_edge(&a.id, &b.id, Some("calls")).unwrap();
        let (_, updated) = store
            .update_node(
                &a.id,
                NodePatch {
                    content: Some("v2".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.rev, 2);
        assert_eq!(updated.history.len(), 1);

        let order: Vec<String> = store
            .get_canvas(&canvas.id)
            .unwrap()
            .nodes
            .iter()
            .map(|n| n.id.clone())
            .collect();

        store.delete_node(&a.id).unwrap();
        assert_eq!(store.get_canvas(&canvas.id).unwrap().edges.len(), 0);

        let (after, back) = store.restore_node(&a.id).unwrap();
        assert_eq!(back.id, a.id);
        assert_eq!(back.parent_id.as_deref(), Some(group.id.as_str()));
        let restored_order: Vec<String> = after.nodes.iter().map(|n| n.id.clone()).collect();
        assert_eq!(restored_order, order);
        assert!(after.edges.contains(&edge));
        assert!(store.restore_node(&a.id).is_err());
    }

    #[test]
    fn enforces_shared_state_limits_and_revisions() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();
        let c = store
            .create_canvas("Shared", CanvasMode::Ui, None, None)
            .unwrap();
        assert_eq!(store.get_shared(&c.id).unwrap().0, 0);

        let (_, ch1) = store
            .set_shared(&c.id, &json!({"filters.region": "eu", "n": 1}), false)
            .unwrap();
        assert_eq!(ch1.rev, 1);

        let (_, same) = store
            .set_shared(&c.id, &json!({"filters.region": "eu"}), false)
            .unwrap();
        assert_eq!(same.rev, 1);
        assert!(same.values.is_empty());

        let (_, ch2) = store
            .set_shared(&c.id, &json!({"filters.region": null, "y": 2}), false)
            .unwrap();
        assert_eq!(ch2.rev, 2);
        assert_eq!(ch2.deleted, vec!["filters.region"]);

        assert!(store.set_shared(&c.id, &json!({"": 1}), false).is_err());
        assert!(
            store
                .set_shared(&c.id, &json!({"__proto__": 1}), false)
                .is_err()
        );
        assert!(store.set_shared(&c.id, &json!([1, 2]), false).is_err());
    }

    #[test]
    fn builds_and_removes_uml_models() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();
        let c = store
            .create_canvas("UML", CanvasMode::Uml, None, None)
            .unwrap();

        let (_, cls, created, rejected) = store
            .uml_define_class(
                &c.id,
                &json!({
                    "name": "Node",
                    "attributes": ["note?: string", "- x, y: number", "map: Map<string, number>", "state.get: any"],
                    "operations": ["resize(w: number, h?: number): void", "state.get()"]
                }),
            )
            .unwrap();
        assert!(created);
        assert_eq!(cls.attributes.len(), 4);
        assert_eq!(cls.attributes[0].optional, Some(true));
        assert_eq!(cls.attributes[3].r#type, "Map<string, number>");
        assert_eq!(rejected, vec!["state.get: any", "state.get()"]);

        store
            .uml_add_sequence(&c.id, &json!({"name": "S", "lifelines": ["P", "Q"]}))
            .unwrap();
        let mut msg_ids = Vec::new();
        for name in ["m0", "m1", "m2", "m3"] {
            let (_, _, msg) = store
                .uml_add_message(&c.id, "S", &json!({"from": "P", "to": "Q", "name": name}))
                .unwrap();
            msg_ids.push(msg.id);
        }
        let (_, _, loop_frag) = store
            .uml_add_fragment(&c.id, "S", &json!({"kind": "loop", "from": 1, "to": 3}))
            .unwrap();
        store
            .uml_add_fragment(&c.id, "S", &json!({"kind": "opt", "from": 2, "to": 2}))
            .unwrap();

        store.uml_remove(&c.id, "message", &msg_ids[2]).unwrap();
        let uml = store.get_uml(&c.id).unwrap();
        assert_eq!(uml.sequences[0].messages.len(), 3);
        assert_eq!(uml.sequences[0].fragments.len(), 1);
        assert_eq!(uml.sequences[0].fragments[0].id, loop_frag.id);
        assert_eq!(uml.sequences[0].fragments[0].from, 1);
        assert_eq!(uml.sequences[0].fragments[0].to, 2);
    }
}
