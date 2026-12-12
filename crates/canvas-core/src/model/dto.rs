//! Summary and projection DTOs (no `impl` blocks).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::canvas_mode::CanvasMode;
use super::node_kind::NodeKind;

/// Summary row returned by `list_canvases`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasSummary {
    /// Stable identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Interaction mode.
    pub mode: CanvasMode,
    /// Workspace session id, if scoped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Parent canvas id for drill-down navigation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_canvas_id: Option<String>,
    /// Related peer canvas ids.
    pub links: Vec<String>,
    /// Number of nodes on the canvas.
    pub nodes: usize,
    /// RFC 3339 last update timestamp.
    pub updated_at: String,
}

/// Workspace session summary returned by `list_sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// Session id, or `None` for the default workspace.
    pub id: Option<String>,
    /// Number of canvases in this workspace.
    pub canvases: usize,
}

/// Flat node entry returned by `list_boards` for quick switchers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardEntry {
    /// Owning canvas id.
    pub canvas_id: String,
    /// Owning canvas name.
    pub canvas_name: String,
    /// Node id.
    pub id: String,
    /// Node title.
    pub title: String,
    /// Node kind.
    #[serde(rename = "type")]
    pub kind: NodeKind,
}

/// Result of writing keys to a canvas's shared state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedChange {
    /// Current revision after the write.
    pub rev: u64,
    /// Keys that changed (with their new values).
    pub values: Map<String, Value>,
    /// Keys that were removed.
    pub deleted: Vec<String>,
}

/// One UI event emitted by an interactive board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEvent {
    /// Monotonic numeric id.
    pub id: u64,
    /// RFC 3339 timestamp.
    pub at: String,
    /// Canvas id.
    pub canvas_id: String,
    /// Node id.
    pub node_id: String,
    /// Event type name.
    #[serde(rename = "type")]
    pub kind: String,
    /// JSON payload.
    pub payload: Value,
}

/// Mapping from an imported snapshot's original id to its newly allocated id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCanvas {
    /// Id in the imported file/bundle.
    pub original_id: String,
    /// Newly assigned id in the store.
    pub id: String,
    /// Imported display name (with optional prefix).
    pub name: String,
}

/// What the user is currently focusing in a viewer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerFocus {
    /// Focused node id, or `None` for overview.
    pub focused_node_id: Option<String>,
    /// RFC 3339 timestamp.
    pub at: String,
}
