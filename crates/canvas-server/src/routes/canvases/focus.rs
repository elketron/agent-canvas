//! `POST /api/canvases/:id/focus` — ask open viewers to focus a canvas or node.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `POST /api/canvases/:id/focus`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub node_id: Option<String>,
}

/// Response body for `POST /api/canvases/:id/focus`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
    pub viewers: usize,
}

/// Endpoint: `POST /api/canvases/:id/focus`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let _ = state.store.write().await.get_canvas(&id)?.clone();
    let session = state.session_of_canvas(&id).await;
    state.broadcast(ServerEvent::Focus {
        canvas_id: id,
        node_id: req.node_id,
        session,
    });
    let viewers = state.events_tx.receiver_count();
    Ok(Json(Response { ok: true, viewers }))
}
