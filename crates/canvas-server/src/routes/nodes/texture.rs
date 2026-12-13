//! `GET /api/nodes/:id/texture.png` — 2× DPR PNG snapshot of an HTML or Mermaid node.

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Endpoint: `GET /api/nodes/:id/texture.png`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let (_, node) = state.store.read().await.find_node(&id)?;
    let out = state.renderer.render_node_snapshot(&node, 2).await?;
    let mut resp = Response::new(axum::body::Body::from(out.png));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{}\"", out.hash.as_str())) {
        resp.headers_mut().insert(header::ETAG, etag);
    }
    Ok(resp)
}
