//! `POST /api/canvases/:id/uml/transitions` & `DELETE /api/canvases/:id/uml/transitions/:id`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlTransition;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Endpoint: `POST /api/canvases/:id/uml/transitions`.
pub async fn add(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<UmlTransition>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, tr) = state.store.write().await.uml_add_transition(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok((StatusCode::CREATED, Json(tr)))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/transitions/:id`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "transition", ref_id).await
}
