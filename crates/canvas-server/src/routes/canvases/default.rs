//! `GET /api/canvases/default` — get or create the `"main"` canvas of a workspace.

use axum::Json;
use axum::extract::{Query, State};
use canvas_core::Canvas;
use serde::Deserialize;

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/canvases/default`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub session: Option<String>,
}

/// Endpoint: `GET /api/canvases/default`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<Request>,
) -> ApiResult<Json<Canvas>> {
    let (canvas, created) = {
        let mut guard = state.store.write().await;
        let before = guard.count_all();
        let c = guard.default_canvas(q.session.as_deref())?;
        (c, guard.count_all() != before)
    };
    if created {
        state.broadcast(ServerEvent::Canvases);
    }
    Ok(Json(canvas))
}
