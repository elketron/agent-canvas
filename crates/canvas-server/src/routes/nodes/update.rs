//! `PATCH /api/nodes/:id` — update node content, metadata, geometry, or state.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use canvas_core::{Node, NodePatch};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Response body for `PATCH /api/nodes/:id`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    #[serde(flatten)]
    pub node: Node,
    pub canvas_id: String,
}

/// Endpoint: `PATCH /api/nodes/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Response>> {
    let raw: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let has_state = raw.as_object().is_some_and(|o| o.contains_key("state"));
    let patch: NodePatch = serde_json::from_value(raw)
        .map_err(|e| ApiError::bad_request(format!("invalid node patch: {e}")))?;

    let (canvas, node) = state.store.write().await.update_node(&id, patch)?;
    state.schedule_node_render(canvas.id.clone(), node.clone());
    state
        .emit_canvas_event(
            &canvas.id,
            "updated",
            Some(node.id.clone()),
            Some(node.title.clone()),
        )
        .await;
    if has_state {
        state.broadcast(ServerEvent::UiState {
            canvas_id: canvas.id.clone(),
            node_id: node.id.clone(),
            state: node.state.clone().unwrap_or(Value::Null),
        });
    }

    Ok(Json(Response {
        node,
        canvas_id: canvas.id,
    }))
}
