//! `POST /api/screenshot` — capture a PNG screenshot via headless Chromium.

use axum::Json;
use axum::extract::State;
use base64::Engine as _;
use canvas_render::{CaptureOptions, WorldBox};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Request payload for `POST /api/screenshot`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub canvas_id: Option<String>,
    pub node_id: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(rename = "box")]
    pub box_rect: Option<WorldBox>,
}

/// Viewport dimensions in the screenshot response.
#[derive(Debug, Serialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// Response payload for `POST /api/screenshot`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub png_base64: String,
    pub source: String,
    pub cdp_url: Option<String>,
    pub canvas_id: String,
    pub node_id: Option<String>,
    pub url: String,
    pub viewport: Viewport,
}

/// Endpoint: `POST /api/screenshot`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Json(req): Json<Request>,
) -> ApiResult<Json<Response>> {
    let (resolved_canvas_id, direct_node) = if let Some(nid) = &req.node_id {
        match state.store.read().await.find_node(nid) {
            Ok((cid, node)) => (req.canvas_id.clone().unwrap_or(cid), Some(node)),
            Err(_) => (
                req.canvas_id.clone().unwrap_or_else(|| "main".to_owned()),
                None,
            ),
        }
    } else {
        (
            req.canvas_id.clone().unwrap_or_else(|| "main".to_owned()),
            None,
        )
    };

    let canvas = state
        .store
        .write()
        .await
        .get_canvas(&resolved_canvas_id)?
        .clone();

    let result = state
        .renderer
        .capture_screenshot(CaptureOptions {
            base_url: state.base_url.clone(),
            canvas_id: Some(resolved_canvas_id),
            canvas: Some(canvas),
            node_id: req.node_id,
            direct_node,
            width: req.width,
            height: req.height,
            box_rect: req.box_rect,
        })
        .await?;

    Ok(Json(Response {
        png_base64: base64::engine::general_purpose::STANDARD.encode(&result.png),
        source: result.source,
        cdp_url: result.cdp_url,
        canvas_id: result.canvas_id,
        node_id: result.node_id,
        url: result.url,
        viewport: Viewport {
            width: result.viewport.0,
            height: result.viewport.1,
        },
    }))
}
