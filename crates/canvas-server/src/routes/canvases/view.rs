//! `POST /api/canvases/:id/view` — report which board the viewer is looking at.

use axum::Json;
use axum::extract::{Path, State};
use canvas_core::ViewerFocus;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::state::CanvasAppState;

/// Request body for `POST /api/canvases/:id/view`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub node_id: Option<String>,
}

/// Response body for `POST /api/canvases/:id/view`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
}

/// Endpoint: `POST /api/canvases/:id/view`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let nid = req.node_id.filter(|s| !s.is_empty());
    {
        let mut guard = state.store.write().await;
        let canvas = guard.get_canvas(&id)?;
        if let Some(ref target) = nid
            && !canvas.nodes.iter().any(|n| &n.id == target)
        {
            return Err(ApiError::bad_request(format!(
                "node \"{target}\" is not on canvas \"{id}\""
            )));
        }
    }
    state.viewer_focus.write().await.insert(
        id,
        ViewerFocus {
            focused_node_id: nid,
            at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        },
    );
    Ok(Json(Response { ok: true }))
}
