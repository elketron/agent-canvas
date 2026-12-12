//! `GET | PUT /api/canvases/:id/uml` — read or replace the UML model.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use canvas_core::UmlModel;
use serde_json::{Map, Value};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Endpoint: `GET /api/canvases/:id/uml`.
pub async fn get(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<UmlModel>> {
    let model = state.store.write().await.get_uml(&id)?;
    Ok(Json(model))
}

/// Endpoint: `PUT /api/canvases/:id/uml`.
pub async fn set(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<UmlModel>> {
    let raw: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let model = state.store.write().await.set_uml(&id, &raw)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok(Json(model))
}
