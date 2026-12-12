//! `POST /api/canvases/:id/uml/sequences` & `DELETE /api/canvases/:id/uml/sequences/:ref`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlSequence;
use serde::Serialize;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `POST /api/canvases/:id/uml/sequences`.
#[derive(Debug, Serialize)]
pub struct AddResponse {
    #[serde(flatten)]
    pub sequence: UmlSequence,
    pub created: bool,
}

/// Endpoint: `POST /api/canvases/:id/uml/sequences`.
pub async fn add(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<AddResponse>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, sequence, created) = state.store.write().await.uml_add_sequence(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(AddResponse { sequence, created })))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/sequences/:ref`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "sequence", ref_id).await
}
