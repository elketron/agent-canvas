//! `GET /api/canvases/:id` — read a canvas with its current viewer focus.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::{Canvas, ViewerFocus};
use serde::Serialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Response body for `GET /api/canvases/:id`.
#[derive(Debug, Serialize)]
pub struct Response {
    #[serde(flatten)]
    pub canvas: Canvas,
    pub viewer: Option<ViewerFocus>,
}

/// Endpoint: `GET /api/canvases/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let (canvas, created) = {
        let mut guard = state.store.write().await;
        let existed = guard.peek_canvas(&id).is_some();
        let c = guard.get_canvas(&id)?.clone();
        (c, !existed)
    };
    if created {
        state.broadcast(ServerEvent::Canvases);
    }
    let viewer = state.viewer_focus.read().await.get(&id).cloned();
    Ok(Json(Response { canvas, viewer }))
}
