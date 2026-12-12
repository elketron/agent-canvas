//! `DELETE /api/annotations/:id` — delete an annotation mark.

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `DELETE /api/annotations/:id`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub ok: bool,
    pub id: String,
    pub canvas_id: String,
}

/// Endpoint: `DELETE /api/annotations/:id`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let (canvas, annotation) = state.store.write().await.delete_annotation(&id)?;
    state
        .emit_canvas_event(&canvas.id, "updated", None, None)
        .await;
    Ok(Json(Response {
        ok: true,
        id: annotation.id,
        canvas_id: canvas.id,
    }))
}
