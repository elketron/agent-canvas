//! `POST /api/canvases/:id/uml/states` & `DELETE /api/canvases/:id/uml/states/:ref`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlState;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Endpoint: `POST /api/canvases/:id/uml/states`.
pub async fn add(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<UmlState>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, st) = state.store.write().await.uml_add_state(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok((StatusCode::CREATED, Json(st)))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/states/:ref`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "state", ref_id).await
}
