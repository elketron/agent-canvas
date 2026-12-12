//! `GET | POST /api/nodes/:id/events` — list or emit interactive UI events for one node.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use canvas_core::{EventQuery, UiEvent};
use serde::Deserialize;
use serde_json::Value;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/nodes/:id/events`.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub since: Option<u64>,
    pub limit: Option<usize>,
    pub clear: Option<String>,
}

/// Request body for `POST /api/nodes/:id/events`.
#[derive(Debug, Deserialize)]
pub struct RecordRequest {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub payload: Option<Value>,
}

/// Endpoint: `GET /api/nodes/:id/events`.
pub async fn list(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<UiEvent>>> {
    let (_, node) = state.store.read().await.find_node(&id)?;
    let mut log = state.event_log.lock().await;
    let out = log.list_events(EventQuery {
        canvas_id: None,
        node_id: Some(&node.id),
        since: q.since,
        limit: q.limit,
        clear: q.clear.as_deref() == Some("1"),
    });
    Ok(Json(out))
}

/// Endpoint: `POST /api/nodes/:id/events`.
pub async fn record(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<RecordRequest>,
) -> ApiResult<(StatusCode, Json<UiEvent>)> {
    let (canvas_id, node) = state.store.read().await.find_node(&id)?;
    let session = state.session_of_canvas(&canvas_id).await;
    let kind = req.kind.as_deref().unwrap_or("event");
    let data = req.payload.unwrap_or(Value::Null);

    let ev = state
        .event_log
        .lock()
        .await
        .record_event(&canvas_id, &node.id, kind, data);
    state.broadcast(ServerEvent::UiEvent {
        canvas_id,
        node_id: node.id,
        event: ev.clone(),
        session,
    });
    Ok((StatusCode::CREATED, Json(ev)))
}
