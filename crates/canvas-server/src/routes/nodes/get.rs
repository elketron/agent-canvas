//! `GET /api/nodes/:id` — fetch one node with its owning `canvasId`.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::Node;
use serde::Serialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `GET /api/nodes/:id`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    #[serde(flatten)]
    pub node: Node,
    pub canvas_id: String,
}

/// Endpoint: `GET /api/nodes/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let (canvas_id, node) = state.store.read().await.find_node(&id)?;
    Ok(Json(Response { node, canvas_id }))
}
