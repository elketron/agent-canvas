//! `POST /api/folders/load` — import `.canvas.json` snapshots from a folder.

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use canvas_core::ImportedCanvas;
use canvas_core::bundle::{FolderLoadError, load_from_folder};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::events::ServerEvent;
use crate::resolved_path::ResolvedPath;
use crate::state::CanvasAppState;

/// Request body for `POST /api/folders/load`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub folder: Option<String>,
    pub name_prefix: Option<String>,
    pub session: Option<String>,
}

/// Response body for `POST /api/folders/load`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub folder: PathBuf,
    pub imported: Vec<ImportedCanvas>,
    pub errors: Vec<FolderLoadError>,
}

/// Endpoint: `POST /api/folders/load`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let folder = ResolvedPath::resolve(&state.root_dir, req.folder.as_deref())?.into_inner();
    let prefix = req.name_prefix.as_deref().unwrap_or("");
    let (imported, errors) = load_from_folder(
        &mut *state.store.write().await,
        &folder,
        prefix,
        req.session.as_deref(),
    )?;
    state.broadcast(ServerEvent::Canvases);
    Ok(Json(Response {
        folder,
        imported,
        errors,
    }))
}
