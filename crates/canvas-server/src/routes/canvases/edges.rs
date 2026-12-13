//! `POST /api/canvases/:id/edges` — connect two nodes on the same canvas.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::Edge;
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::state::CanvasAppState;

/// Request body for `POST /api/canvases/:id/edges`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub from: Option<String>,
    pub to: Option<String>,
    pub label: Option<String>,
}

/// Endpoint: `POST /api/canvases/:id/edges`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(_id): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<(StatusCode, Json<Edge>)> {
    let from = req
        .from
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("from is required"))?;
    let to = req
        .to
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("to is required"))?;
    let (canvas, edge) = state
        .store
        .write()
        .await
        .add_edge(from, to, req.label.as_deref())?;
    state
        .emit_canvas_event(&canvas.id, "updated", None, None)
        .await;
    Ok((StatusCode::CREATED, Json(edge)))
}
