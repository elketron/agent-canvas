//! MCP tool schemas and execution handlers, split by domain.

mod annotations;
mod bundles;
mod canvases;
mod nodes;
mod screenshot;
mod state;
mod uml;

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::client::McpClient;

/// MCP tool descriptor sent in `tools/list` (no `impl` block).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSpec {
    /// Tool name.
    pub name: &'static str,
    /// Human/LLM-facing description.
    pub description: &'static str,
    /// JSON Schema for tool arguments.
    pub input_schema: Value,
}

/// One MCP content block returned by `tools/call` (no `impl` block).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ContentBlock {
    /// Plain text block.
    Text { text: String },
    /// Base64-encoded image block.
    Image {
        data: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
}

/// Complete list of all 39 MCP tools.
#[must_use]
pub fn tool_specs() -> Vec<ToolSpec> {
    let mut specs = Vec::with_capacity(39);
    specs.extend(canvases::specs());
    specs.extend(bundles::specs());
    specs.extend(nodes::specs());
    specs.extend(state::specs());
    specs.extend(annotations::specs());
    specs.extend(uml::specs());
    specs.extend(screenshot::specs());
    specs
}

/// Dispatch a tool call by `name` with arguments `args` and resolved `session`.
///
/// # Errors
///
/// Returns an error string when validation fails or the backend returns an error.
pub async fn run_tool(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    if let Some(res) = canvases::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = bundles::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = nodes::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = state::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = annotations::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = uml::run(client, name, args, session).await {
        return res;
    }
    if let Some(res) = screenshot::run(client, name, args, session).await {
        return res;
    }
    Err(format!("unknown tool {name}"))
}

pub(super) fn canvas_prop() -> Value {
    json!({
        "canvas": { "type": "string", "description": "Canvas id (default: the \"main\" canvas of the session). Use list_canvases to see ids." },
        "session": { "type": "string", "description": "Workspace to act in (default: the calling agent session). The user opens it with ?session=<id>." }
    })
}

pub(super) fn geom_props() -> Value {
    json!({
        "x": { "type": "number", "description": "Left position in canvas px. Omit to auto-place next to the previous item." },
        "y": { "type": "number", "description": "Top position in canvas px. Omit to auto-place." },
        "width": { "type": "number" },
        "height": { "type": "number" }
    })
}

pub(super) fn merge_props(chunks: &[&Value]) -> Value {
    let mut props = serde_json::Map::new();
    for chunk in chunks {
        if let Some(obj) = chunk.as_object() {
            for (k, v) in obj {
                props.insert(k.clone(), v.clone());
            }
        }
    }
    json!({
        "type": "object",
        "properties": props,
    })
}

#[allow(clippy::needless_pass_by_value)]
pub(super) fn schema(props: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": props,
        "required": required,
    })
}

pub(super) fn schema_from_merged(chunks: &[&Value], required: &[&str]) -> Value {
    let mut base = merge_props(chunks);
    if let Some(obj) = base.as_object_mut() {
        obj.insert("required".to_owned(), json!(required));
    }
    base
}

#[allow(clippy::unnecessary_wraps)]
pub(super) fn text_block(text: String) -> Result<Vec<ContentBlock>, String> {
    Ok(vec![ContentBlock::Text { text }])
}

pub(super) fn req_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} is required"))
}

pub(super) fn str_of<'a>(val: &'a Value, key: &str) -> &'a str {
    val.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(super) fn preview_state(state: &Value) -> Value {
    let encoded = serde_json::to_string(state).unwrap_or_default();
    if encoded.len() > 500 {
        let head: String = encoded.chars().take(500).collect();
        Value::String(format!("{head}… ({} chars)", encoded.len()))
    } else {
        state.clone()
    }
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
