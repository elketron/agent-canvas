//! Pure UI state structs and enums for modals, drags, UML views, and annotations (no `impl` blocks).

use canvas_core::{NodeKind, NodeMove, UmlMove, Version};
use egui::Pos2;

/// One breadcrumb ancestor in subgraph drill-down navigation.
#[derive(Debug, Clone)]
pub struct TrailItem {
    pub id: String,
    pub name: String,
    pub from_node_id: Option<String>,
}

/// One entry in back/forward canvas navigation history.
#[derive(Debug, Clone)]
pub struct NavEntry {
    pub id: String,
    pub name: String,
    pub trail: Vec<TrailItem>,
    pub view: (f32, f32, f32),
}

/// Active drag or resize operation on the infinite canvas.
#[derive(Debug, Clone)]
pub struct CanvasDrag {
    pub kind: CanvasDragKind,
    pub node_id: String,
    pub start_world: Pos2,
    pub initial_moves: Vec<NodeMove>,
}

/// Whether the user is moving or resizing a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasDragKind {
    Move,
    Resize,
}

/// Active drag on a UML class or state box.
#[derive(Debug, Clone)]
pub struct UmlDrag {
    pub kind: &'static str,
    pub id: String,
    pub start_world: Pos2,
    pub start_pos: (f64, f64),
    pub initial_moves: Vec<UmlMove>,
}

/// Which UML diagram tab is active.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UmlView {
    #[default]
    Classes,
    States {
        class_id: String,
    },
    Sequence {
        id: String,
    },
}

/// Selected UML element in UML mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmlSelection {
    pub kind: String,
    pub id: String,
}

/// Active annotation drawing tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnnTool {
    #[default]
    Pin,
    Stroke,
    Arrow,
    Rect,
    Text,
}

/// An in-progress annotation mark being drawn on the canvas.
#[derive(Debug, Clone)]
pub struct AnnotDraft {
    pub kind: AnnTool,
    pub node_id: Option<String>,
    pub origin: (f64, f64),
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub points: Vec<f64>,
}

/// Node source & metadata editor dialog state.
#[derive(Debug, Clone)]
pub struct EditorModal {
    pub node_id: String,
    pub kind: NodeKind,
    pub author: String,
    pub title: String,
    pub content: String,
    pub subtitle: String,
    pub group: String,
    pub meta: String,
    pub sub_canvas_id: String,
    pub color: String,
    pub versions: Vec<VersionEntry>,
    pub selected_version: usize,
}

/// Version entry inside [`EditorModal`].
#[derive(Debug, Clone)]
pub struct VersionEntry {
    pub label: String,
    pub title: String,
    pub content: String,
}

/// Build a [`VersionEntry`] from a historical [`Version`].
#[must_use]
pub fn version_entry(idx: usize, v: &Version) -> VersionEntry {
    VersionEntry {
        label: format!("v{} · {}", idx + 1, v.at),
        title: v.title.clone(),
        content: v.content.clone(),
    }
}

/// Annotation comment/label editor dialog state.
#[derive(Debug, Clone)]
pub struct AnnotModal {
    pub id: String,
    pub is_text_label: bool,
    pub is_rect: bool,
    pub where_label: String,
    pub text: String,
    pub original_text: String,
    pub reply: String,
    pub is_sent: bool,
}

/// Send annotations batch dialog state.
#[derive(Debug, Clone)]
pub struct SendAnnotsModal {
    pub summary: String,
    pub message: String,
}

/// New canvas dialog state.
#[derive(Debug, Clone)]
pub struct NewCanvasModal {
    pub name: String,
    pub mode_idx: usize,
}

/// Related canvases dialog state.
#[derive(Debug, Clone, Default)]
pub struct RelatedModal {
    pub query: String,
}

/// Quick switcher (`Ctrl+K`) modal state.
#[derive(Debug, Clone, Default)]
pub struct SwitcherModal {
    pub query: String,
    pub selected_idx: usize,
    pub loading: bool,
}

/// Generated UML code modal state.
#[derive(Debug, Clone)]
pub struct CodeModal {
    pub lang: String,
    pub code: String,
    pub meta: String,
}

/// Bundle export/import path prompt modal state.
#[derive(Debug, Clone)]
pub struct BundlePathModal {
    pub is_export: bool,
    pub html: bool,
    pub path: String,
}
