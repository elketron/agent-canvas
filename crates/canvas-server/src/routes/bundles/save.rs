//! `POST /api/bundles/save` — write an `.acanvas` bundle file to disk.

use std::collections::HashSet;
use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use canvas_core::bundle::export_bundle;
use canvas_core::{CanvasMode, Error as CoreError};
use serde::{Deserialize, Serialize};

use crate::bundle_path::BundlePath;
use crate::error::{ApiError, ApiResult};
use crate::resolved_path::ResolvedPath;
use crate::state::CanvasAppState;

/// Request body for `POST /api/bundles/save`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub canvas: Option<String>,
    pub canvas_ids: Option<Vec<String>>,
    pub file: Option<String>,
    pub links: Option<bool>,
    pub format: Option<Format>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Acanvas,
    Html,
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
    if let Some(c) = req
        .canvas
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        ids.insert(0, c.to_owned());
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));

    let include_links = req.links != Some(false);
    let (path, root, canvases, bytes) = if matches!(req.format, Some(Format::Html)) {
        let mut path = ResolvedPath::resolve(&state.root_dir, req.file.as_deref())?.into_inner();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
        {
            path.as_mut_os_string().push(".html");
        }
        let mut list = state
            .store
            .write()
            .await
            .connected_canvases(&ids, include_links)?;
        let first = list
            .first()
            .ok_or_else(|| ApiError::bad_request("canvas is required"))?;
        if first.mode() == CanvasMode::Ui {
            return Err(ApiError::bad_request(
                "UI canvases cannot be exported as HTML",
            ));
        }
        let root = first.id.clone();
        list.retain(|c| c.mode() != CanvasMode::Ui);
        let html = state.renderer.export_html(&list).await?;
        let canvases = list
            .into_iter()
            .map(|c| SavedBundleCanvas {
                mode: c.mode().label().to_owned(),
                id: c.id,
                name: c.name,
            })
            .collect();
        (path, root, canvases, html.into_bytes())
    } else {
        let path = BundlePath::resolve(&state.root_dir, req.file.as_deref())?.into_inner();
        let exported = export_bundle(&mut *state.store.write().await, &ids, include_links)?;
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
        (path, exported.manifest.root, canvases, exported.bytes)
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
    }
    tokio::fs::write(&path, &bytes)
        .await
        .map_err(|e| CoreError::io(&path, e))?;

    Ok(Json(Response {
        file: path,
        bytes: bytes.len(),
        root,
        canvases,
    }))
}
