//! `GET /api/ui-events` — read recorded UI events from interactive boards.

use axum::Json;
use axum::extract::{Query, State};
use canvas_core::{EventQuery, UiEvent};
use serde::Deserialize;

use crate::state::CanvasAppState;

/// Query parameters for `GET /api/ui-events`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub canvas: Option<String>,
    pub node: Option<String>,
    pub since: Option<u64>,
    pub limit: Option<usize>,
    pub clear: Option<String>,
}

/// Endpoint: `GET /api/ui-events`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<Request>,
) -> Json<Vec<UiEvent>> {
    let mut log = state.event_log.lock().await;
    let list = log.list_events(EventQuery {
        canvas_id: q.canvas.as_deref().filter(|s| !s.is_empty()),
        node_id: q.node.as_deref().filter(|s| !s.is_empty()),
        since: q.since,
        limit: q.limit,
        clear: q.clear.as_deref() == Some("1"),
    });
    Json(list)
}
