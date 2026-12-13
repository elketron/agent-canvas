//! `GET /api/annotations` — list annotations across canvases or for one canvas.

use axum::Json;
use axum::extract::{Query, State};
use canvas_core::AnnotationView;
use serde::Deserialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/annotations`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub canvas: Option<String>,
    pub status: Option<String>,
}

/// Endpoint: `GET /api/annotations`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<Request>,
) -> ApiResult<Json<Vec<AnnotationView>>> {
    let mut guard = state.store.write().await;
    let list = guard.list_annotations(
        q.canvas.as_deref().filter(|s| !s.is_empty()),
        q.status.as_deref().filter(|s| !s.is_empty()),
    )?;
    Ok(Json(list))
}
