//! Backend transport messages and URL helpers.

mod worker;

pub use worker::BackendClient;

use std::fmt::Write as _;
use std::path::PathBuf;

use canvas_core::{
    Annotation, AnnotationBatch, BoardEntry, Canvas, CanvasSummary, DockLayout, Edge, Node,
    NodeMove, UmlMove,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::values::ServerUrl;

/// Configuration for [`crate::client::BackendClient`].
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Target `canvas-server` URL.
    pub server_url: ServerUrl,
    /// When `true`, start `canvas-server` automatically if nothing is listening yet.
    pub auto_start: bool,
    /// Working directory for auto-started `canvas-server` (`data/server.log`).
    pub root_dir: PathBuf,
    /// Optional initial canvas id to open.
    pub initial_canvas: Option<String>,
    /// Limit discovery to this workspace. Unscoped viewers browse all sessions.
    pub initial_session: Option<String>,
}

impl ClientConfig {
    /// The wildcard is for list requests only, never for writes or viewer focus.
    pub(crate) fn browse_scope(&self) -> String {
        self.initial_session.clone().unwrap_or_else(|| "*".to_owned())
    }
}

/// Commands pushed from the egui UI thread to the background tokio client.
#[derive(Debug, Clone)]
pub enum BackendCommand {
    /// Fetch all canvas summaries for the session.
    ListCanvases { session: String },
    /// Resolve default canvas id for a session and load it.
    OpenDefaultCanvas { session: String },
    /// Fetch one canvas (and its summary list).
    LoadCanvas {
        id: String,
        focus_node: Option<String>,
    },
    /// Fetch all boards across canvases in `session` for Quick Switcher.
    LoadBoards { session: String },
    /// Create a new canvas.
    CreateCanvas {
        name: String,
        mode: String,
        session: String,
        parent_canvas_id: Option<String>,
        link_from_node_id: Option<String>,
    },
    /// Patch canvas metadata (`mode`, `name`, `layout`).
    PatchCanvas {
        canvas_id: String,
        patch: Value,
    },
    /// Delete a canvas.
    DeleteCanvas { canvas_id: String },
    /// Link or unlink two canvases laterally.
    ToggleCanvasLink {
        canvas_id: String,
        other_id: String,
        link: bool,
    },
    /// Export a `.acanvas` bundle to `dest`.
    SaveBundle {
        canvas_id: String,
        html: bool,
        dest: PathBuf,
    },
    /// Import a `.acanvas` bundle from `path`.
    LoadBundle {
        path: PathBuf,
        session: String,
    },
    /// Add a node to `canvas_id`.
    CreateNode {
        canvas_id: String,
        body: Value,
    },
    /// Patch a node (`title`, `content`, `x/y/w/h`, `collapsed`, etc.).
    PatchNode {
        node_id: String,
        patch: Value,
        refresh_canvas: bool,
    },
    /// Delete a node.
    DeleteNode { node_id: String },
    /// Restore a deleted node.
    RestoreNode { node_id: String },
    /// Batch move/resize nodes.
    MoveNodes {
        canvas_id: String,
        moves: Vec<NodeMove>,
    },
    /// Batch move UML classes/states.
    MoveUml {
        canvas_id: String,
        moves: Vec<UmlMove>,
    },
    /// Create an edge between two nodes.
    ConnectNodes {
        canvas_id: String,
        from: String,
        to: String,
    },
    /// Delete an edge.
    DeleteEdge { edge_id: String },
    /// Update a node's interactive `canvas.state`.
    SetNodeState { node_id: String, state: Value },
    /// Patch or replace a canvas's `canvas.shared` store.
    PatchShared {
        canvas_id: String,
        values: Map<String, Value>,
        replace: bool,
    },
    /// Emit an interactive UI event.
    EmitUiEvent {
        node_id: String,
        event_type: String,
        payload: Option<Value>,
    },
    /// Create an annotation mark.
    CreateAnnotation {
        canvas_id: String,
        body: Value,
        open_editor_after: bool,
    },
    /// Patch an annotation mark (`text` or `status`).
    PatchAnnotation {
        id: String,
        patch: Value,
    },
    /// Delete an annotation mark.
    DeleteAnnotation { id: String },
    /// Send open annotations to the agent.
    SendAnnotations {
        canvas_id: String,
        message: String,
    },
    /// Fetch generated UML code (`typescript` or `python`).
    GenerateUmlCode {
        canvas_id: String,
        lang: String,
    },
    /// Fetch PNG snapshot bytes for `/api/nodes/{id}/texture.png`.
    FetchTexture {
        node_id: String,
        request_id: u64,
    },
    /// Notify the backend which canvas/node the viewer is currently focused on.
    ReportView {
        canvas_id: String,
        node_id: Option<String>,
    },
}

/// Updates pushed from the background worker back to the egui UI thread.
#[derive(Debug)]
pub enum BackendUpdate {
    /// Connection state changed (`true` = WebSocket live).
    Connection { live: bool, boot_id: Option<String> },
    /// Server list of canvases arrived.
    Canvases(Vec<CanvasSummary>),
    /// Full canvas loaded or refreshed.
    CanvasLoaded {
        canvas: Box<Canvas>,
        focus_node: Option<String>,
    },
    /// Created a new canvas.
    CanvasCreated(Box<Canvas>),
    /// Deleted a canvas.
    CanvasDeleted(String),
    /// Canvas links updated.
    CanvasLinksUpdated {
        canvas_id: String,
        links: Vec<String>,
    },
    /// Board directory for Quick Switcher.
    BoardsLoaded(Vec<BoardEntry>),
    /// Node created.
    NodeCreated { canvas_id: String, node: Box<Node> },
    /// Edge created.
    EdgeCreated { canvas_id: String, edge: Edge },
    /// Annotation created.
    AnnotationCreated {
        canvas_id: String,
        annotation: Annotation,
        open_editor_after: bool,
    },
    /// Annotation updated.
    AnnotationUpdated(Annotation),
    /// Annotation batch sent.
    AnnotationsSent { sent_ids: Vec<String> },
    /// UML codegen result.
    UmlCode {
        language: String,
        code: String,
    },
    /// Decoded snapshot for an HTML or Mermaid node.
    TextureLoaded {
        node_id: String,
        request_id: u64,
        image: Option<egui::ColorImage>,
        hash: Option<String>,
    },
    /// Live WebSocket event arrived from `canvas-server`.
    WsEvent(WireServerEvent),
    /// Non-fatal status or error message to show as a toast.
    Toast { message: String, is_error: bool },
}

/// Deserialized envelope for [`canvas_server::ServerEvent`] received over `/api/ws`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WireServerEvent {
    /// Initial handshake.
    Hello {
        #[serde(rename = "bootId")]
        boot_id: String,
    },
    /// Canvas directory changed.
    Canvases,
    /// Canvas or node mutated.
    #[serde(rename_all = "camelCase")]
    Canvas {
        canvas_id: String,
        action: String,
        node_id: Option<String>,
        title: Option<String>,
        session: Option<String>,
    },
    /// Agent requested focus.
    #[serde(rename_all = "camelCase")]
    Focus {
        canvas_id: String,
        node_id: Option<String>,
        session: Option<String>,
    },
    /// User sent annotations.
    #[serde(rename_all = "camelCase")]
    Annotations {
        canvas_id: String,
        batch: AnnotationBatch,
        session: Option<String>,
    },
    /// Node interactive state updated.
    #[serde(rename_all = "camelCase")]
    UiState {
        canvas_id: String,
        node_id: String,
        state: Value,
    },
    /// Canvas shared state updated.
    #[serde(rename_all = "camelCase")]
    UiShared {
        canvas_id: String,
        session: Option<String>,
        rev: u64,
        values: Map<String, Value>,
        #[serde(default)]
        deleted: Vec<String>,
    },
    /// Interactive UI event emitted.
    #[serde(rename_all = "camelCase")]
    UiEvent {
        canvas_id: String,
        node_id: String,
        session: Option<String>,
    },
    /// 2× DPR snapshot rendered in background.
    #[serde(rename_all = "camelCase")]
    NodeTextureUpdated {
        canvas_id: String,
        node_id: String,
        hash: String,
        rev: u64,
    },
}

/// Helper used by dock layout persistence payloads.
#[must_use]
pub fn layout_patch(layout: &DockLayout) -> Value {
    serde_json::json!({ "layout": layout })
}

/// Percent-encode a query/path segment.
#[must_use]
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
