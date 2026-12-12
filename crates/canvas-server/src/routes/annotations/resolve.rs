//! `POST /api/annotations/resolve` — mark multiple annotations resolved with optional reply.

use std::collections::HashSet;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{ApiError, ApiResult};
use crate::state::CanvasAppState;

/// Request body for `POST /api/annotations/resolve`.
#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub ids: Vec<String>,
    pub reply: Option<String>,
}

/// Response body for `POST /api/annotations/resolve`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub resolved: Vec<String>,
}

/// Endpoint: `POST /api/annotations/resolve`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    if req.ids.is_empty() {
        return Err(ApiError::bad_request("field \"ids\" is required"));
    }

    let mut patch_map = Map::new();
    patch_map.insert("status".to_owned(), Value::String("resolved".to_owned()));
    if let Some(reply) = req.reply {
        patch_map.insert("reply".to_owned(), Value::String(reply));
    }
    let patch_val = Value::Object(patch_map);

    let mut resolved = Vec::new();
    let mut touched_canvases = HashSet::new();
    {
        let mut guard = state.store.write().await;
        for id in req.ids {
            if let Ok((canvas, ann)) = guard.update_annotation(&id, &patch_val) {
                resolved.push(ann.id);
                touched_canvases.insert(canvas.id);
            }
        }
    }
    for cid in touched_canvases {
        state.emit_canvas_event(&cid, "updated", None, None).await;
    }

    Ok(Json(Response { resolved }))
}
