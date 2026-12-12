//! Screenshot MCP tool.

use serde_json::{Value, json};

use super::{ContentBlock, ToolSpec, merge_props, str_of, url_encode};
use crate::client::McpClient;

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "screenshot",
        description: "Capture a PNG screenshot of a canvas (or a single item by node_id) and return it as an MCP image block alongside metadata. Renders HTML/Mermaid boards at 2x DPR (cached) and composes full canvases, cards, notes, UML models, and annotations via warm headless Chromium.",
        input_schema: merge_props(&[&json!({
            "canvas": { "type": "string", "description": "Canvas id (default: the session's main canvas)." },
            "node_id": { "type": "string", "description": "Optional node id to capture just that item (auto-resolves its canvas)." },
            "width": { "type": "number", "description": "Viewport width in px for headless capture (default 1440)." },
            "height": { "type": "number", "description": "Viewport height in px for headless capture (default 900)." }
        })]),
    }]
}

pub(super) async fn run(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Vec<ContentBlock>, String>> {
    if name != "screenshot" {
        return None;
    }
    Some(screenshot(client, args, session).await)
}

async fn screenshot(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let mut canvas_id = args
        .get("canvas")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if canvas_id.is_none() && session.is_some() {
        canvas_id = Some(client.resolve_canvas(args, session).await?);
    }
    let node_id = args
        .get("node_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut node_title = None;
    let mut node_type = None;
    if let Some(nid) = &node_id {
        let n = client
            .api("GET", &format!("/api/nodes/{}", url_encode(nid)), None)
            .await?;
        canvas_id = n.get("canvasId").and_then(Value::as_str).map(str::to_owned);
        node_title = n.get("title").and_then(Value::as_str).map(str::to_owned);
        node_type = n.get("type").and_then(Value::as_str).map(str::to_owned);
    } else if let Some(cid) = &canvas_id {
        let _ = client
            .api("GET", &format!("/api/canvases/{}", url_encode(cid)), None)
            .await?;
    }

    let shot = client
        .api(
            "POST",
            "/api/screenshot",
            Some(json!({
                "canvasId": canvas_id,
                "nodeId": node_id,
                "width": args.get("width"),
                "height": args.get("height"),
            })),
        )
        .await?;

    let shot_cid = str_of(&shot, "canvasId");
    let canvas_info = client
        .api(
            "GET",
            &format!("/api/canvases/{}", url_encode(shot_cid)),
            None,
        )
        .await
        .ok();
    let canvas_name = canvas_info
        .as_ref()
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .map_or_else(String::new, |n| format!(" (\"{n}\")"));
    let scope = if let Some(nid) = shot.get("nodeId").and_then(Value::as_str) {
        match (&node_type, &node_title) {
            (Some(t), Some(title)) => format!("Node: {nid} ({t}: \"{title}\")"),
            _ => format!("Node: {nid}"),
        }
    } else {
        "Scope: full canvas viewport".to_owned()
    };
    let source = match shot.get("cdpUrl").and_then(Value::as_str) {
        Some(cdp) => format!("Source: {} via {cdp}", str_of(&shot, "source")),
        None => format!("Source: {}", str_of(&shot, "source")),
    };
    let vp = format!(
        "Viewport: {}x{}",
        shot["viewport"]["width"], shot["viewport"]["height"]
    );
    let url = format!("URL: {}", str_of(&shot, "url"));

    Ok(vec![
        ContentBlock::Image {
            data: str_of(&shot, "pngBase64").to_owned(),
            mime_type: "image/png".to_owned(),
        },
        ContentBlock::Text {
            text: [
                format!("Canvas: {shot_cid}{canvas_name}"),
                scope,
                source,
                vp,
                url,
            ]
            .join(" · "),
        },
    ])
}
