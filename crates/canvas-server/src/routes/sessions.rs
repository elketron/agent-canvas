//! `GET /api/sessions` — workspace sessions in use.

use axum::Json;
use axum::extract::State;
use canvas_core::SessionInfo;

use crate::state::CanvasAppState;

/// Endpoint: `GET /api/sessions`.
pub async fn endpoint(State(state): State<CanvasAppState>) -> Json<Vec<SessionInfo>> {
    let guard = state.store.read().await;
    Json(guard.list_sessions())
}
