//! UML endpoints (`/api/canvases/:id/uml/*`).

pub mod classes;
pub mod code;
pub mod fragments;
pub mod messages;
pub mod model;
pub mod positions;
pub mod relations;
pub mod sequences;
pub mod states;
pub mod transitions;

use axum::Json;
use serde::Serialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Shared response for deleting any UML element.
#[derive(Debug, Serialize)]
pub struct RemoveResponse {
    pub ok: bool,
    pub removed: String,
}

pub(super) async fn remove_kind(
    state: CanvasAppState,
    id: String,
    kind: &str,
    ref_id: String,
) -> ApiResult<Json<RemoveResponse>> {
    let (_, removed) = state
        .store
        .write()
        .await
        .uml_remove(&id, kind, &ref_id)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    Ok(Json(RemoveResponse { ok: true, removed }))
}
