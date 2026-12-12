//! `GET /api/cache/:hash` — serve content-addressed PNG snapshots.

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use canvas_render::SnapshotHash;

use crate::error::{ApiError, ApiResult};
use crate::state::CanvasAppState;

/// Endpoint: `GET /api/cache/:hash`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(raw_hash): Path<String>,
) -> ApiResult<Response> {
    let hash_str = raw_hash.strip_suffix(".png").unwrap_or(&raw_hash);
    let hash = SnapshotHash::parse(hash_str)
        .ok_or_else(|| ApiError::not_found("cached snapshot not found"))?;
    let png = state
        .renderer
        .cache()
        .get(&hash)
        .ok_or_else(|| ApiError::not_found("cached snapshot not found"))?;

    let mut resp = Response::new(axum::body::Body::from(png));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    Ok(resp)
}
