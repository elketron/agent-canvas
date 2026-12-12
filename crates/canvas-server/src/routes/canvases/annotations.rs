//! `/api/canvases/:id/annotations[/send]` — list, create, or send annotations on one canvas.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use canvas_core::{Annotation, AnnotationBatch, AnnotationView};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/canvases/:id/annotations`.
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub status: Option<String>,
}

/// Request body for `POST /api/canvases/:id/annotations/send`.
#[derive(Debug, Deserialize)]
pub struct SendRequest {
    pub ids: Option<Vec<String>>,
    pub message: Option<String>,
}

/// Response body for `POST /api/canvases/:id/annotations/send`.
#[derive(Debug, Serialize)]
pub struct SendResponse {
    pub batch: AnnotationBatch,
    pub sent: Vec<String>,
}

/// Endpoint: `GET /api/canvases/:id/annotations`.
pub async fn list(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<AnnotationView>>> {
    let mut guard = state.store.write().await;
    let out = guard.list_annotations(Some(&id), q.status.as_deref().filter(|s| !s.is_empty()))?;
    Ok(Json(out))
}

/// Endpoint: `POST /api/canvases/:id/annotations`.
pub async fn add(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Annotation>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let ann = state.store.write().await.add_annotation(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok((StatusCode::CREATED, Json(ann)))
}

/// Endpoint: `POST /api/canvases/:id/annotations/send`.
pub async fn send(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<SendRequest>,
) -> ApiResult<Json<SendResponse>> {
    let (canvas, batch, dispatched) = state.store.write().await.send_annotations(
        &id,
        req.ids.as_deref(),
        req.message.as_deref(),
    )?;
    let sent: Vec<String> = dispatched.into_iter().map(|a| a.id).collect();
    state.broadcast(ServerEvent::Annotations {
        canvas_id: canvas.id,
        batch: batch.clone(),
        session: canvas.session,
    });
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok(Json(SendResponse { batch, sent }))
}
