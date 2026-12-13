//! `POST /api/bundles/import` — import raw `.acanvas` zip bytes uploaded by a client.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use canvas_core::ImportedCanvas;
use canvas_core::bundle::import_bundle;
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Query parameters for `POST /api/bundles/import`.
#[derive(Debug, Deserialize)]
pub struct RequestQuery {
    pub prefix: Option<String>,
    pub session: Option<String>,
}

/// Response body for `POST /api/bundles/import`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub imported: Vec<ImportedCanvas>,
    pub root: String,
}

/// Endpoint: `POST /api/bundles/import`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Query(q): Query<RequestQuery>,
    body: Bytes,
) -> ApiResult<Json<Response>> {
    let result = import_bundle(
        &mut *state.store.write().await,
        &body,
        q.prefix.as_deref().unwrap_or(""),
        q.session.as_deref(),
    )?;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response {
        imported: result.imported,
        root: result.root,
    }))
}
