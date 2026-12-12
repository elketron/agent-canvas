//! `PATCH /api/annotations/:id` — update an annotation mark.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use canvas_core::Annotation;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `PATCH /api/annotations/:id`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    #[serde(flatten)]
    pub annotation: Annotation,
    pub canvas_id: String,
}

/// Endpoint: `PATCH /api/annotations/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Response>> {
    let patch: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };

    let (canvas, annotation) = state.store.write().await.update_annotation(&id, &patch)?;
    state
        .emit_canvas_event(&canvas.id, "updated", None, None)
        .await;

    Ok(Json(Response {
        annotation,
        canvas_id: canvas.id,
    }))
}
