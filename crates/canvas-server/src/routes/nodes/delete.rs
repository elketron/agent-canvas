//! `DELETE /api/nodes/:id` — delete a node (saved in undo buffer).

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Response body for `DELETE /api/nodes/:id`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
}

/// Endpoint: `DELETE /api/nodes/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let canvas = state.store.write().await.delete_node(&id)?;
    state.event_log.lock().await.remove_node_events(&id);
    state
        .emit_canvas_event(&canvas.id, "deleted", Some(id), None)
        .await;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response { ok: true }))
}
