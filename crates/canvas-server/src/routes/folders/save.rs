//! `POST /api/folders/save` — save canvases to a folder as `.canvas.json` files.

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use canvas_core::bundle::{SavedCanvasFile, save_to_folder};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::resolved_path::ResolvedPath;
use crate::state::CanvasAppState;

/// Request body for `POST /api/folders/save`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub folder: Option<String>,
    pub canvas_ids: Option<Vec<String>>,
    pub session: Option<String>,
}

/// Response body for `POST /api/folders/save`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub folder: PathBuf,
    pub saved: Vec<SavedCanvasFile>,
}

/// Endpoint: `POST /api/folders/save`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let folder = ResolvedPath::resolve(&state.root_dir, req.folder.as_deref())?.into_inner();
    let saved = save_to_folder(
        &mut *state.store.write().await,
        &folder,
        req.canvas_ids.as_deref(),
        req.session.as_deref(),
    )?;
    Ok(Json(Response { folder, saved }))
}
