//! `DELETE /api/canvases/:id` — delete a canvas and clean up symmetric links.

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Response body for `DELETE /api/canvases/:id`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
}

/// Endpoint: `DELETE /api/canvases/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let affected = state.store.write().await.delete_canvas(&id)?;
    state.viewer_focus.write().await.remove(&id);
    for other_id in affected {
        state
            .emit_canvas_event(&other_id, "updated", None, None)
            .await;
    }
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response { ok: true }))
}
