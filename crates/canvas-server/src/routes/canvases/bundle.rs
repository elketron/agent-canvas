//! `GET /api/canvases/:id/bundle` — download a canvas and its connected canvases as `.acanvas`.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use canvas_core::bundle::{BUNDLE_EXTENSION, export_bundle};
use serde::Deserialize;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/canvases/:id/bundle`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub links: Option<String>,
}

/// Endpoint: `GET /api/canvases/:id/bundle`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Query(q): Query<Request>,
) -> ApiResult<Response> {
    let include_links = q.links.as_deref() != Some("0");
    let (exported, canvas_name) = {
        let mut guard = state.store.write().await;
        let name = guard.get_canvas(&id)?.name.clone();
        let exported = export_bundle(&mut guard, &[id], include_links)?;
        (exported, name)
    };

    let clean_name: String = canvas_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ' ' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = clean_name.trim();
    let file_name = format!(
        "{}{BUNDLE_EXTENSION}",
        if trimmed.is_empty() {
            exported.manifest.root.as_str()
        } else {
            trimmed
        }
    )
    .replace('"', "");

    let mut resp = Response::new(axum::body::Body::from(exported.bytes));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{file_name}\"")) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, disp);
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    Ok(resp)
}
