//! `POST /api/nodes/:id/restore` — undo a node deletion.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::Node;
use serde::Serialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Response body for `POST /api/nodes/:id/restore`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    #[serde(flatten)]
    pub node: Node,
    pub canvas_id: String,
}

/// Endpoint: `POST /api/nodes/:id/restore`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Response>> {
    let (canvas, node) = state.store.write().await.restore_node(&id)?;
    state.schedule_node_render(canvas.id.clone(), node.clone());
    state
        .emit_canvas_event(
            &canvas.id,
            "created",
            Some(node.id.clone()),
            Some(node.title.clone()),
        )
        .await;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response {
        node,
        canvas_id: canvas.id,
    }))
}
