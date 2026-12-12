//! `POST /api/canvases` — create a new canvas.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use canvas_core::{Canvas, CanvasMode};
use serde::Deserialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `POST /api/canvases`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub name: Option<String>,
    pub mode: Option<CanvasMode>,
    pub parent_canvas_id: Option<String>,
    pub session: Option<String>,
}

/// Endpoint: `POST /api/canvases`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<(StatusCode, Json<Canvas>)> {
    let name = req
        .name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Untitled");
    let canvas = state.store.write().await.create_canvas(
        name,
        req.mode.unwrap_or_default(),
        req.parent_canvas_id.as_deref(),
        req.session.as_deref(),
    )?;
    state.broadcast(ServerEvent::Canvases);
    Ok((StatusCode::CREATED, Json(canvas)))
}
