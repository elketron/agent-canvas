//! `POST /api/canvases/:id/nodes` — add a node to a canvas.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::{AddNodeInput, Node};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Endpoint: `POST /api/canvases/:id/nodes`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(input): Json<AddNodeInput>,
) -> ApiResult<(StatusCode, Json<Node>)> {
    let node = state.store.write().await.add_node(&id, input)?;
    state.schedule_node_render(id.clone(), node.clone());
    state
        .emit_canvas_event(&id, "created", Some(node.id.clone()), Some(node.title.clone()))
        .await;
    state.broadcast(ServerEvent::Canvases);
    Ok((StatusCode::CREATED, Json(node)))
}
