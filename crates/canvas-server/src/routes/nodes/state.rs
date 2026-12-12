//! `GET | PUT | PATCH /api/nodes/:id/state` — read or push per-node interactive UI state.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `PUT | PATCH /api/nodes/:id/state`.
#[derive(Debug, Deserialize)]
pub struct UpdateRequest {
    pub state: Option<Value>,
}

/// Response body for `/api/nodes/:id/state`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub node_id: String,
    pub state: Value,
}

/// Endpoint: `GET /api/nodes/:id/state`.
pub async fn get(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let (_, node) = state.store.read().await.find_node(&id)?;
    Ok(Json(Response {
        node_id: node.id,
        state: node.state.unwrap_or(Value::Null),
    }))
}

/// Endpoint: `PUT | PATCH /api/nodes/:id/state`.
pub async fn set(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateRequest>,
) -> ApiResult<Json<Response>> {
    let (canvas, node) = state.store.write().await.set_node_state(&id, req.state)?;
    let state_val = node.state.unwrap_or(Value::Null);
    state.broadcast(ServerEvent::UiState {
        canvas_id: canvas.id,
        node_id: node.id.clone(),
        state: state_val.clone(),
    });
    Ok(Json(Response {
        node_id: node.id,
        state: state_val,
    }))
}
