//! `GET /api/canvases` — list canvases in one workspace or across all workspaces (`session=*`).

use axum::Json;
use axum::extract::{Query, State};
use canvas_core::CanvasSummary;
use serde::Deserialize;

use crate::state::CanvasAppState;

/// Query parameters for `GET /api/canvases`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub session: Option<String>,
}

/// Endpoint: `GET /api/canvases`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<Request>,
) -> Json<Vec<CanvasSummary>> {
    let guard = state.store.read().await;
    Json(guard.list_canvases(q.session.as_deref()))
}
