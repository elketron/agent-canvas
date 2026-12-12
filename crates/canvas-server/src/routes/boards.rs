//! `GET /api/boards` — flat node index for quick switchers.

use axum::Json;
use axum::extract::{Query, State};
use canvas_core::BoardEntry;
use serde::Deserialize;

use crate::state::CanvasAppState;

/// Query parameters for `GET /api/boards`.
#[derive(Debug, Deserialize)]
pub struct Request {
    /// Optional workspace session filter (`*` for all).
    pub session: Option<String>,
}

/// Endpoint: `GET /api/boards`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<Request>,
) -> Json<Vec<BoardEntry>> {
    let guard = state.store.read().await;
    Json(guard.list_boards(q.session.as_deref()))
}
