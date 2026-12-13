//! `PATCH /api/canvases/:id/positions` — batch move/resize nodes on a canvas.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::{Canvas, NodeMove};
use serde::Deserialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Request body for `PATCH /api/canvases/:id/positions`.
#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub moves: Vec<NodeMove>,
}

/// Endpoint: `PATCH /api/canvases/:id/positions`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Canvas>> {
    let canvas = state.store.write().await.move_nodes(&id, &req.moves)?;
    for mv in &req.moves {
        if (mv.w.is_some() || mv.h.is_some())
            && let Some(node) = canvas.node(&mv.id)
        {
            state.schedule_node_render(id.clone(), node.clone());
        }
    }
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok(Json(canvas))
}
