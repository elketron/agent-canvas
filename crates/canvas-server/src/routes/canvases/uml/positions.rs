//! `PATCH /api/canvases/:id/uml/positions` — move UML class or state boxes.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::UmlMove;
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Request body for `PATCH /api/canvases/:id/uml/positions`.
#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub moves: Vec<UmlMove>,
}

/// Response body for `PATCH /api/canvases/:id/uml/positions`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
}

/// Endpoint: `PATCH /api/canvases/:id/uml/positions`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let _ = state.store.write().await.uml_move(&id, &req.moves)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok(Json(Response { ok: true }))
}
