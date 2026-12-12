//! Node creation, reading, updating, deletion, and edge connection MCP tools.

use serde_json::{Value, json};

use super::{
    ContentBlock, ToolSpec, canvas_prop, geom_props, merge_props, req_str, schema,
    schema_from_merged, str_of, text_block, url_encode,
};
use crate::client::McpClient;

#[allow(clippy::too_many_lines)]
pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    let gp = geom_props();
    vec![
        ToolSpec {
            name: "create_html_board",
            description: "Draw a UI mockup as a board: a complete HTML document rendered live in a sandboxed iframe (scripts allowed). CDN scripts work, e.g. <script src=\"https://cdn.tailwindcss.com\"></script>. Size the board to the viewport you design for (default 960x640; e.g. 390x844 for mobile, 1280x800 for desktop). Include all CSS/JS inline.",
            input_schema: schema_from_merged(
                &[
                    &json!({ "title": { "type": "string" }, "html": { "type": "string" } }),
                    &cp,
                    &gp,
                ],
                &["title", "html"],
            ),
        },
        ToolSpec {
            name: "create_ui",
            description: "Create an INTERACTIVE app board (best on mode='ui'): Lua 5.4 script composed with `aether-components` widgets that runs live in egui and talks back to the agent.\nDefine `function render(ui, canvas) ... end` using:\n  Layout: ui.column(fn), ui.row(fn), ui.grid(cols, fn), ui.split_h(ratio, l, r), ui.scroll(fn), ui.card(opts, fn), ui.space(px), ui.divider()\n  Text/Status: ui.heading(t), ui.section(t), ui.text(t), ui.muted(t), ui.badge(t, tone), ui.metric(label, val, opts), ui.progress(frac, opts)\n  Inputs: ui.button(label, opts, fn), ui.input(key, opts), ui.multiline(key, opts), ui.checkbox(label, v, fn), ui.toggle(label, v, fn), ui.select(key, options, opts), ui.slider(key, min, max, opts), ui.tabs(key, labels)\n  Data: ui.table(cols, rows, opts), ui.kv(k, v), ui.markdown(t), ui.code(lang, s), ui.sparkline(vals, opts), ui.bar_chart(labels, vals, opts)\n  Bridge: canvas.state.get()/.set(v)/.update(patch), canvas.shared.get(k)/.all()/.set(k,v)/.delete(k)/.on(k,fn), canvas.emit(type, payload), canvas.notify(text), canvas.set_title(t), canvas.open(id), canvas.focus(id), canvas.on('state', fn), canvas.node, canvas.theme.\nPass `lua` for native Lua UI boards (recommended). Legacy `html` is also accepted for backwards compatibility.",
            input_schema: schema_from_merged(
                &[
                    &json!({
                        "title": { "type": "string" },
                        "lua": { "type": "string", "description": "Lua 5.4 script defining function render(ui, canvas) ... end." },
                        "html": { "type": "string", "description": "Optional legacy HTML fallback if `lua` is omitted." },
                        "state": { "type": "object", "description": "Optional initial JSON state." }
                    }),
                    &cp,
                    &gp,
                ],
                &["title"],
            ),
        },
        ToolSpec {
            name: "create_diagram",
            description: "Draw a diagram from Mermaid source (flowchart, sequenceDiagram, classDiagram, erDiagram, stateDiagram-v2, C4Context, architecture-beta, gantt, mindmap, …). Good for architecture, data flow, and component relationships. Do not wrap in ``` fences.",
            input_schema: schema_from_merged(
                &[
                    &json!({ "title": { "type": "string" }, "mermaid": { "type": "string" } }),
                    &cp,
                    &gp,
                ],
                &["title", "mermaid"],
            ),
        },
        ToolSpec {
            name: "create_card",
            description: "Create a compact interactive diagram node card (best used on a mode='diagram' canvas with `connect` arrows between cards). Clicking the card on the canvas spotlights its connected edges/neighbors and opens `details` (Markdown + code snippets) in the Inspector Drawer.",
            input_schema: schema_from_merged(
                &[
                    &json!({
                        "title": { "type": "string", "description": "Node title, e.g. file path or service name" },
                        "subtitle": { "type": "string", "description": "Short 1-line role shown on the card" },
                        "group": { "type": "string", "description": "Layer/category pill, e.g. \"MCP\", \"Server\", \"UI\", \"Storage\"" },
                        "color": { "type": "string", "description": "Hex accent color, e.g. \"#60a5fa\", \"#a78bfa\", \"#34d399\", \"#fb7185\", \"#fbbf24\"" },
                        "meta": { "type": "string", "description": "Compact monospace metadata, e.g. \"163 LOC\" or \"Port 4477\"" },
                        "details": { "type": "string", "description": "Full Markdown explanation, symbols, and code snippets shown in the Inspector Drawer" },
                        "parent_id": { "type": "string", "description": "Optional parent group node id to place this card inside a subgraph container." },
                        "sub_canvas_id": { "type": "string", "description": "Optional drill-down child canvas id (adds a Dive-In button to open the deeper subgraph)." }
                    }),
                    &cp,
                    &gp,
                ],
                &["title"],
            ),
        },
        ToolSpec {
            name: "create_group",
            description: "Create a collapsible subgraph container on the canvas (best in mode='diagram'). Pass `children` (array of node ids) to group them and auto-fit padded bounds around them! Dragging the group moves its children together; collapsing hides children and reroutes external arrows to the group. Optionally set `sub_canvas_id` for drill-down into a dedicated subgraph canvas.",
            input_schema: schema_from_merged(
                &[
                    &json!({
                        "title": { "type": "string", "description": "Subgraph title, e.g. 'Backend Server & Storage'" },
                        "subtitle": { "type": "string", "description": "Short summary shown in header / collapsed state" },
                        "color": { "type": "string", "description": "Hex accent color, e.g. \"#60a5fa\", \"#a78bfa\", \"#34d399\", \"#fb7185\"" },
                        "meta": { "type": "string", "description": "Optional compact metadata tag" },
                        "details": { "type": "string", "description": "Markdown description shown in Inspector Drawer when clicked" },
                        "children": { "type": "array", "items": { "type": "string" }, "description": "Node ids to assign into this subgraph (also auto-sizes the container if x/y/width/height omitted)" },
                        "parent_id": { "type": "string", "description": "Optional outer group node id for nested subgraphs" },
                        "collapsed": { "type": "boolean", "description": "Start collapsed into a compact summary node" },
                        "sub_canvas_id": { "type": "string", "description": "Optional drill-down canvas id for diving deeper into this subgraph" }
                    }),
                    &cp,
                    &gp,
                ],
                &["title"],
            ),
        },
        ToolSpec {
            name: "create_note",
            description: "Add a markdown sticky note — annotations, decisions, open questions, explanations next to boards.",
            input_schema: schema_from_merged(
                &[
                    &json!({
                        "text": { "type": "string", "description": "Markdown" },
                        "title": { "type": "string" }
                    }),
                    &cp,
                    &gp,
                ],
                &["text"],
            ),
        },
        ToolSpec {
            name: "get_node",
            description: "Get one item's full content (HTML / Mermaid / markdown) and metadata, including how many previous versions exist.",
            input_schema: merge_props(&[&json!({
                "id": { "type": "string" },
                "node_id": { "type": "string", "description": "Alias for id" }
            })]),
        },
        ToolSpec {
            name: "update_node",
            description: "Change an item. Either pass full `content`, or `edits` (exact find/replace pairs applied in order — cheaper for small changes to big HTML). Also moves/resizes/renames. Previous content is kept as a version the user can restore.",
            input_schema: merge_props(&[
                &json!({
                    "id": { "type": "string" },
                    "node_id": { "type": "string", "description": "Alias for id" },
                    "title": { "type": "string" },
                    "subtitle": { "type": "string" },
                    "group": { "type": "string" },
                    "color": { "type": "string" },
                    "meta": { "type": "string" },
                    "parent_id": { "type": "string", "description": "Assign/change parent group id (pass empty string to ungroup)" },
                    "collapsed": { "type": "boolean", "description": "Collapse or expand a group subgraph" },
                    "sub_canvas_id": { "type": "string", "description": "Link/unlink a drill-down child canvas id" },
                    "children": { "type": "array", "items": { "type": "string" }, "description": "For group nodes: replace member child node ids" },
                    "content": { "type": "string", "description": "Full replacement content" },
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": { "find": { "type": "string" }, "replace": { "type": "string" } },
                            "required": ["find", "replace"]
                        }
                    }
                }),
                &gp,
            ]),
        },
        ToolSpec {
            name: "delete_node",
            description: "Delete an item (and its arrows).",
            input_schema: merge_props(&[&json!({
                "id": { "type": "string" },
                "node_id": { "type": "string", "description": "Alias for id" }
            })]),
        },
        ToolSpec {
            name: "connect",
            description: "Draw an arrow between two items on the same canvas, e.g. screen flow (login → dashboard) or diagram → mockup.",
            input_schema: schema(
                json!({
                    "from": { "type": "string" },
                    "to": { "type": "string" },
                    "label": { "type": "string" }
                }),
                &["from", "to"],
            ),
        },
        ToolSpec {
            name: "disconnect",
            description: "Remove an arrow by edge id.",
            input_schema: schema(
                json!({
                    "edge_id": { "type": "string" }
                }),
                &["edge_id"],
            ),
        },
    ]
}

pub(super) async fn run(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Vec<ContentBlock>, String>> {
    match name {
        "create_html_board" => Some(create_html_board(client, args, session).await),
        "create_ui" => Some(create_ui(client, args, session).await),
        "create_diagram" => Some(create_diagram(client, args, session).await),
        "create_card" => Some(create_card(client, args, session).await),
        "create_group" => Some(create_group(client, args, session).await),
        "create_note" => Some(create_note(client, args, session).await),
        "get_node" => Some(get_node(client, args).await),
        "update_node" => Some(update_node(client, args).await),
        "delete_node" => Some(delete_node(client, args).await),
        "connect" => Some(connect(client, args).await),
        "disconnect" => Some(disconnect(client, args).await),
        _ => None,
    }
}

async fn create_html_board(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let title = req_str(args, "title")?;
    let html = req_str(args, "html")?;
    create_node(client, "html", args, &html, &title, json!({}), session).await
}

async fn create_ui(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let title = req_str(args, "title")?;
    let lua = args
        .get("lua")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let (kind, body) = if let Some(script) = lua {
        ("ui", script)
    } else if let Some(html) = args
        .get("html")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        ("html", html.to_owned())
    } else {
        return Err("lua (or html) is required".to_owned());
    };
    let mut patched = args.clone();
    if let Some(obj) = patched.as_object_mut() {
        if !obj.contains_key("width") {
            obj.insert("width".to_owned(), json!(520));
        }
        if !obj.contains_key("height") {
            obj.insert("height".to_owned(), json!(660));
        }
    }
    let extra = args
        .get("state")
        .map_or_else(|| json!({}), |st| json!({ "state": st }));
    create_node(client, kind, &patched, &body, &title, extra, session).await
}

async fn create_diagram(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let title = req_str(args, "title")?;
    let mermaid = req_str(args, "mermaid")?;
    let stripped = strip_mermaid_fences(&mermaid);
    create_node(client, "diagram", args, &stripped, &title, json!({}), session).await
}

async fn create_card(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let title = req_str(args, "title")?;
    let details = args.get("details").and_then(Value::as_str).unwrap_or("");
    create_node(
        client,
        "card",
        args,
        details,
        &title,
        json!({
            "subtitle": args.get("subtitle"),
            "group": args.get("group"),
            "color": args.get("color"),
            "meta": args.get("meta"),
            "parentId": args.get("parent_id"),
            "subCanvasId": args.get("sub_canvas_id"),
        }),
        session,
    )
    .await
}

async fn create_group(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let title = req_str(args, "title")?;
    let details = args.get("details").and_then(Value::as_str).unwrap_or("");
    create_node(
        client,
        "group",
        args,
        details,
        &title,
        json!({
            "subtitle": args.get("subtitle"),
            "color": args.get("color"),
            "meta": args.get("meta"),
            "children": args.get("children"),
            "parentId": args.get("parent_id"),
            "collapsed": args.get("collapsed"),
            "subCanvasId": args.get("sub_canvas_id"),
        }),
        session,
    )
    .await
}

async fn create_note(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let text = req_str(args, "text")?;
    let title = args
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Note")
        .to_owned();
    create_node(client, "note", args, &text, &title, json!({}), session).await
}

async fn get_node(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let id = args
        .get("id")
        .or_else(|| args.get("node_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| "id (or node_id) is required".to_owned())?;
    let mut n = client
        .api("GET", &format!("/api/nodes/{}", url_encode(id)), None)
        .await?;
    let content = n
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let versions = n
        .get("history")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
        + 1;
    if let Some(obj) = n.as_object_mut() {
        obj.remove("history");
        obj.remove("content");
        obj.insert("versions".to_owned(), json!(versions));
    }
    text_block(format!(
        "{}\n--- content ---\n{content}",
        serde_json::to_string(&n).unwrap_or_default()
    ))
}

async fn update_node(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let id = args
        .get("id")
        .or_else(|| args.get("node_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| "id (or node_id) is required".to_owned())?;
    let enc_id = url_encode(id);
    let mut content = args.get("content").and_then(Value::as_str).map(str::to_owned);
    if let Some(edits) = args.get("edits").and_then(Value::as_array)
        && !edits.is_empty()
    {
        let mut cur = if let Some(c) = content {
            c
        } else {
            let node = client
                .api("GET", &format!("/api/nodes/{enc_id}"), None)
                .await?;
            node.get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        for (i, edit) in edits.iter().enumerate() {
            let find = edit.get("find").and_then(Value::as_str).unwrap_or_default();
            let replace = edit
                .get("replace")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(at) = cur.find(find) else {
                return Err(format!(
                    "edit #{}: \"find\" text not found; nothing was changed",
                    i + 1
                ));
            };
            cur = format!("{}{replace}{}", &cur[..at], &cur[at + find.len()..]);
        }
        content = Some(cur);
    }
    let n = client
        .api(
            "PATCH",
            &format!("/api/nodes/{enc_id}"),
            Some(json!({
                "title": args.get("title"),
                "subtitle": args.get("subtitle"),
                "group": args.get("group"),
                "color": args.get("color"),
                "meta": args.get("meta"),
                "parentId": args.get("parent_id"),
                "collapsed": args.get("collapsed"),
                "subCanvasId": args.get("sub_canvas_id"),
                "children": args.get("children"),
                "content": content,
                "x": args.get("x"),
                "y": args.get("y"),
                "w": args.get("width"),
                "h": args.get("height"),
            })),
        )
        .await?;
    let versions = n
        .get("history")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
        + 1;
    text_block(format!(
        "Updated \"{}\" (id={}, version {versions}) at ({}, {}) size {}x{}.",
        str_of(&n, "title"),
        str_of(&n, "id"),
        n["x"],
        n["y"],
        n["w"],
        n["h"]
    ))
}

async fn delete_node(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let id = args
        .get("id")
        .or_else(|| args.get("node_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| "id (or node_id) is required".to_owned())?;
    client
        .api("DELETE", &format!("/api/nodes/{}", url_encode(id)), None)
        .await?;
    text_block(format!("Deleted {id}."))
}

async fn connect(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let e = client
        .api("POST", "/api/canvases/_/edges", Some(args.clone()))
        .await?;
    text_block(format!(
        "Connected {} → {} (edge id={}).",
        str_of(args, "from"),
        str_of(args, "to"),
        str_of(&e, "id")
    ))
}

async fn disconnect(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let eid = req_str(args, "edge_id")?;
    client
        .api("DELETE", &format!("/api/edges/{}", url_encode(&eid)), None)
        .await?;
    text_block(format!("Removed {eid}."))
}

async fn create_node(
    client: &McpClient,
    kind: &str,
    args: &Value,
    content: &str,
    title: &str,
    extra: Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let mut payload = serde_json::Map::new();
    payload.insert("type".to_owned(), Value::String(kind.to_owned()));
    payload.insert("title".to_owned(), Value::String(title.to_owned()));
    payload.insert("content".to_owned(), Value::String(content.to_owned()));
    payload.insert("author".to_owned(), Value::String("agent".to_owned()));
    for (dst, src) in [("x", "x"), ("y", "y"), ("w", "width"), ("h", "height")] {
        if let Some(v) = args.get(src)
            && !v.is_null()
        {
            payload.insert(dst.to_owned(), v.clone());
        }
    }
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            if !v.is_null() {
                payload.insert(k.clone(), v.clone());
            }
        }
    }
    let n = client
        .api(
            "POST",
            &format!("/api/canvases/{}/nodes", url_encode(&canvas)),
            Some(Value::Object(payload)),
        )
        .await?;
    let nid = str_of(&n, "id");
    text_block(format!(
        "Created {kind} \"{}\" id={nid} on canvas \"{canvas}\" at ({}, {}) size {}x{}.\nView: {}",
        str_of(&n, "title"),
        n["x"],
        n["y"],
        n["w"],
        n["h"],
        client.view_url(Some(&canvas), Some(nid), session)
    ))
}

fn strip_mermaid_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_start = trimmed
        .strip_prefix("```mermaid")
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);
    without_start
        .trim_start()
        .strip_suffix("```")
        .unwrap_or(without_start)
        .trim()
        .to_owned()
}
