//! `GET /api/nodes/:id/render` & `/api/nodes/:id/app` — standalone HTML rendering.

use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};
use canvas_core::{MERMAID_THEME, NodeKind};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

const MERMAID_ESM: &str = "https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.esm.min.mjs";

/// Endpoint: `GET /api/nodes/:id/render` and `/api/nodes/:id/app`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let (_canvas_id, node) = state.store.read().await.find_node(&id)?;

    let html = match node.kind {
        NodeKind::Html => node.content.clone(),
        NodeKind::Diagram => {
            let title = esc_html(&node.title);
            let body = esc_html(&node.content);
            format!(
                r#"<!doctype html><html><head><meta charset="utf-8"><title>{title}</title></head>
<body style="margin:0;background:#0e0e0f;min-height:100vh;display:grid;place-items:center">
<pre class="mermaid">{body}</pre>
<script type="module">import m from "{MERMAID_ESM}";const t={MERMAID_THEME};m.initialize({{startOnLoad:false,theme:"base",securityLevel:"strict",fontFamily:t.fontFamily,themeVariables:t}});await m.run({{querySelector:".mermaid"}});</script>
</body></html>"#
            )
        }
        NodeKind::Box | NodeKind::Card | NodeKind::Group => {
            let title = esc_html(&node.title);
            let content = esc_html(&node.content);
            let group_html = node.group.as_ref().map_or_else(String::new, |g| {
                let color = esc_html(node.color.as_deref().unwrap_or("#8a82cc"));
                let meta = node
                    .meta
                    .as_ref()
                    .map_or_else(String::new, |m| format!(" · {}", esc_html(m)));
                format!(
                    "<div style=\"font-size:12px;font-weight:700;text-transform:uppercase;letter-spacing:.08em;color:{color}\">{}{meta}</div>",
                    esc_html(g)
                )
            });
            let sub_html = node.subtitle.as_ref().map_or_else(String::new, |s| {
                format!(
                    "<p style=\"color:#8a8880;margin-top:0\">{}</p>",
                    esc_html(s)
                )
            });
            format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
                 <body style=\"font:15px/1.6 'JetBrains Mono',ui-monospace,monospace;background:#0e0e0f;color:#c2c0b6;max-width:760px;margin:40px auto;padding:0 20px\">\
                 {group_html}<h1 style=\"margin:6px 0\">{title}</h1>{sub_html}\
                 <pre style=\"white-space:pre-wrap;background:#171718;padding:16px;border-radius:10px;border:1px solid #222224\">{content}</pre></body></html>"
            )
        }
        NodeKind::Ui => {
            let title = esc_html(&node.title);
            let content = esc_html(&node.content);
            format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
                 <body style=\"font:13px/1.5 'JetBrains Mono',ui-monospace,monospace;background:#0e0e0f;color:#c2c0b6;max-width:760px;margin:40px auto;padding:0 16px\">\
                 <h1>{title}</h1><p style=\"color:#8a8880\">Interactive Lua UI board (open in the native Agent Canvas viewer).</p>\
                 <pre style=\"white-space:pre-wrap;background:#171718;padding:16px;border-radius:4px;border:1px solid #222224\">{content}</pre></body></html>"
            )
        }
        NodeKind::Note => {
            let title = esc_html(&node.title);
            let content = esc_html(&node.content);
            format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
                 <body style=\"font:15px/1.5 'JetBrains Mono',ui-monospace,monospace;background:#0e0e0f;color:#c2c0b6;max-width:720px;margin:40px auto;padding:0 16px\">\
                 <h1>{title}</h1><pre style=\"white-space:pre-wrap\">{content}</pre></body></html>"
            )
        }
    };

    let mut resp = Html(html).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}
