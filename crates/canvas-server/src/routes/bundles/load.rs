//! `POST /api/bundles/load` — load an `.acanvas` bundle from disk.

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use canvas_core::ImportedCanvas;
use canvas_core::bundle::import_bundle;
use serde::{Deserialize, Serialize};

use crate::bundle_path::BundlePath;
use crate::error::{ApiError, ApiResult};
use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request body for `POST /api/bundles/load`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub file: Option<String>,
    pub name_prefix: Option<String>,
    pub session: Option<String>,
}

/// Response body for `POST /api/bundles/load`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub file: PathBuf,
    pub imported: Vec<ImportedCanvas>,
    pub root: String,
}

/// Endpoint: `POST /api/bundles/load`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let path = BundlePath::resolve(&state.root_dir, req.file.as_deref())?.into_inner();
    let bytes = std::fs::read(&path).map_err(|_| {
        ApiError::bad_request(format!("bundle not found or unreadable: {}", path.display()))
    })?;
    let prefix = req.name_prefix.as_deref().unwrap_or("");
    let result = import_bundle(
        &mut *state.store.write().await,
        &bytes,
        prefix,
        req.session.as_deref(),
    )?;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response {
        file: path,
        imported: result.imported,
        root: result.root,
    }))
}
