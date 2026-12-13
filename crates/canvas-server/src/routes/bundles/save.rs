//! `POST /api/bundles/save` — write an `.acanvas` bundle file to disk.

use std::collections::HashSet;
use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use canvas_core::Error as CoreError;
use canvas_core::bundle::export_bundle;
use serde::{Deserialize, Serialize};

use crate::bundle_path::BundlePath;
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Request body for `POST /api/bundles/save`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub canvas: Option<String>,
    pub canvas_ids: Option<Vec<String>>,
    pub file: Option<String>,
    pub links: Option<bool>,
}

/// Summary row for one canvas packed into the bundle.
#[derive(Debug, Serialize)]
pub struct SavedBundleCanvas {
    pub id: String,
    pub name: String,
    pub mode: String,
}

/// Response body for `POST /api/bundles/save`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub file: PathBuf,
    pub bytes: usize,
    pub root: String,
    pub canvases: Vec<SavedBundleCanvas>,
}

/// Endpoint: `POST /api/bundles/save`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let mut ids: Vec<String> = req
        .canvas_ids
        .unwrap_or_default()
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(c) = req.canvas.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ids.insert(0, c.to_owned());
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));

    let path = BundlePath::resolve(&state.root_dir, req.file.as_deref())?.into_inner();
    let include_links = req.links != Some(false);
    let exported = export_bundle(&mut *state.store.write().await, &ids, include_links)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
    }
    std::fs::write(&path, &exported.bytes).map_err(|e| CoreError::io(&path, e))?;

    let canvases = exported
        .manifest
        .canvases
        .into_iter()
        .map(|c| SavedBundleCanvas {
            id: c.id,
            name: c.name,
            mode: c.mode,
        })
        .collect();

    Ok(Json(Response {
        file: path,
        bytes: exported.bytes.len(),
        root: exported.manifest.root,
        canvases,
    }))
}
