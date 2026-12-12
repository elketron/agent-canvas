//! `DELETE /api/edges/:id` — remove an edge between two nodes.

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `DELETE /api/edges/:id`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
}

/// Endpoint: `DELETE /api/edges/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let canvas = state.store.write().await.delete_edge(&id)?;
    state
        .emit_canvas_event(&canvas.id, "updated", None, None)
        .await;
    Ok(Json(Response { ok: true }))
}
