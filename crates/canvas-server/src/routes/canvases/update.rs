//! `PATCH /api/canvases/:id` — update canvas name, mode, layout, parent, or flows.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::{Canvas, CanvasPatch};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Endpoint: `PATCH /api/canvases/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(patch): Json<CanvasPatch>,
) -> ApiResult<Json<Canvas>> {
    let canvas = state.store.write().await.update_canvas(&id, patch)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(canvas))
}
