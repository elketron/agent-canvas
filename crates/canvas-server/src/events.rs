//! Live events broadcast over SSE (`/api/events`) and WebSocket (`/api/ws`) (no `impl` blocks).

use canvas_core::{AnnotationBatch, UiEvent};
use serde::Serialize;
use serde_json::{Map, Value};

/// Event envelope pushed to connected viewers and MCP event followers.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ServerEvent {
    /// Sent immediately when a client connects.
    Hello {
        /// Random boot identifier for detecting server restarts.
        #[serde(rename = "bootId")]
        boot_id: String,
    },
    /// The list of canvases changed.
    Canvases,
    /// One canvas or node changed.
    #[serde(rename_all = "camelCase")]
    Canvas {
        /// Canvas id.
        canvas_id: String,
        /// `"created"`, `"updated"`, or `"deleted"`.
        action: String,
        /// Optional node id.
        #[serde(skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
        /// Optional node title.
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Session workspace id if scoped.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Agent requested the viewer to focus a canvas or node.
    #[serde(rename_all = "camelCase")]
    Focus {
        /// Canvas id.
        canvas_id: String,
        /// Target node id if any.
        #[serde(skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
        /// Session workspace id if scoped.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// User sent an annotation batch to the agent.
    #[serde(rename_all = "camelCase")]
    Annotations {
        /// Canvas id.
        canvas_id: String,
        /// Batch descriptor.
        batch: AnnotationBatch,
        /// Session workspace id if scoped.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Agent or host updated an interactive node's state.
    #[serde(rename_all = "camelCase")]
    UiState {
        /// Canvas id.
        canvas_id: String,
        /// Node id.
        node_id: String,
        /// New state JSON.
        state: Value,
    },
    /// Shared canvas state changed.
    #[serde(rename_all = "camelCase")]
    UiShared {
        /// Canvas id.
        canvas_id: String,
        /// Session workspace id if scoped.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        /// New shared revision.
        rev: u64,
        /// Changed keys.
        values: Map<String, Value>,
        /// Deleted keys.
        deleted: Vec<String>,
    },
    /// Interactive UI emitted an event.
    #[serde(rename_all = "camelCase")]
    UiEvent {
        /// Canvas id.
        canvas_id: String,
        /// Node id.
        node_id: String,
        /// Recorded event.
        event: UiEvent,
        /// Session workspace id if scoped.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Background 2× DPR PNG snapshot for an HTML or Mermaid node finished rendering.
    #[serde(rename_all = "camelCase")]
    NodeTextureUpdated {
        /// Canvas id.
        canvas_id: String,
        /// Node id.
        node_id: String,
        /// Cache key (`sha256` hex).
        hash: String,
        /// Node revision when rendered.
        rev: u64,
    },
}
