//! `POST /api/canvases/:id/links` & `DELETE /api/canvases/:id/links/:to`.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::Canvas;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `POST /api/canvases/:id/links`.
#[derive(Debug, Deserialize)]
pub struct LinkRequest {
    pub to: Option<String>,
}

/// Response body for link/unlink endpoints.
#[derive(Debug, Serialize)]
pub struct Response {
    pub canvas: Canvas,
    pub linked: Canvas,
}

/// Endpoint: `POST /api/canvases/:id/links`.
pub async fn link(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<LinkRequest>,
) -> ApiResult<Json<Response>> {
    let Some(to) = req.to.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ApiError::bad_request("field \"to\" is required"));
    };
    let (canvas, linked) = state.store.write().await.link_canvases(&id, to, true)?;
    emit_link_events(&state, &canvas.id, &linked.id).await;
    Ok(Json(Response { canvas, linked }))
}

/// Endpoint: `DELETE /api/canvases/:id/links/:to`.
pub async fn unlink(
    State(state): State<CanvasAppState>,
    Path((id, to)): Path<(String, String)>,
) -> ApiResult<Json<Response>> {
    let (canvas, linked) = state.store.write().await.link_canvases(&id, &to, false)?;
    emit_link_events(&state, &canvas.id, &linked.id).await;
    Ok(Json(Response { canvas, linked }))
}

async fn emit_link_events(state: &CanvasAppState, a: &str, b: &str) {
    state.emit_canvas_event(a, "updated", None, None).await;
    state.emit_canvas_event(b, "updated", None, None).await;
    state.broadcast(ServerEvent::Canvases);
}
