//! `GET | PATCH | PUT /api/canvases/:id/shared` — canvas-wide shared UI state.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `PATCH | PUT /api/canvases/:id/shared`.
#[derive(Debug, Deserialize)]
pub struct WriteRequest {
    #[serde(default)]
    pub values: Value,
    #[serde(default)]
    pub replace: bool,
}

/// Response body for `GET /api/canvases/:id/shared`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetResponse {
    pub canvas_id: String,
    pub rev: u64,
    pub values: Map<String, Value>,
}

/// Response body for `PATCH | PUT /api/canvases/:id/shared`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteResponse {
    pub canvas_id: String,
    pub rev: u64,
    pub values: Map<String, Value>,
    pub deleted: Vec<String>,
}

/// Endpoint: `GET /api/canvases/:id/shared`.
pub async fn get(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<GetResponse>> {
    let (rev, values) = state.store.write().await.get_shared(&id)?;
    Ok(Json(GetResponse {
        canvas_id: id,
        rev,
        values,
    }))
}

/// Endpoint: `PATCH /api/canvases/:id/shared`.
pub async fn patch(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<WriteRequest>,
) -> ApiResult<Json<WriteResponse>> {
    write_shared(&state, id, req, false).await
}

/// Endpoint: `PUT /api/canvases/:id/shared`.
pub async fn put(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<WriteRequest>,
) -> ApiResult<Json<WriteResponse>> {
    write_shared(&state, id, req, true).await
}

async fn write_shared(
    state: &CanvasAppState,
    id: String,
    req: WriteRequest,
    force_replace: bool,
) -> ApiResult<Json<WriteResponse>> {
    let values = if req.values.is_null() {
        Value::Object(Map::new())
    } else {
        req.values
    };
    let replace = force_replace || req.replace;
    let (canvas, change) = state.store.write().await.set_shared(&id, &values, replace)?;
    if !change.values.is_empty() || !change.deleted.is_empty() {
        state.broadcast(ServerEvent::UiShared {
            canvas_id: canvas.id,
            session: canvas.session,
            rev: change.rev,
            values: change.values.clone(),
            deleted: change.deleted.clone(),
        });
    }
    Ok(Json(WriteResponse {
        canvas_id: id,
        rev: change.rev,
        values: change.values,
        deleted: change.deleted,
    }))
}
