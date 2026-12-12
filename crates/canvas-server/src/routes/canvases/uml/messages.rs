//! `POST /api/canvases/:id/uml/sequences/:seq/messages` & `DELETE /api/canvases/:id/uml/messages/:id`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlMessage;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Endpoint: `POST /api/canvases/:id/uml/sequences/:seq/messages`.
pub async fn add(
    State(state): State<CanvasAppState>,
    Path((id, seq)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<UmlMessage>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, _, msg) = state
        .store
        .write()
        .await
        .uml_add_message(&id, &seq, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok((StatusCode::CREATED, Json(msg)))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/messages/:id`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "message", ref_id).await
}
