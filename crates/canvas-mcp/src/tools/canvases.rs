//! Canvas workspace, mode, linking, and focus MCP tools.

use serde_json::{Value, json};

use super::{
    ContentBlock, ToolSpec, canvas_prop, merge_props, preview_state, req_str, schema, str_of,
    text_block, url_encode,
};
use crate::client::McpClient;

pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    vec![
        ToolSpec {
            name: "list_canvases",
            description: "List the canvases of this session's workspace (or of every session with all_sessions: true), with mode, node counts and related-canvas links.",
            input_schema: merge_props(&[&cp, &json!({
                "all_sessions": { "type": "boolean", "description": "List the canvases of every session, not just this one." }
            })]),
        },
        ToolSpec {
            name: "create_canvas",
            description: "Create a new canvas, e.g. one per project or topic. Set mode=\"ui\" for a non-infinite workspace with dockable boards (best for interactive apps), mode=\"diagram\" for interactive click-through node graphs, mode=\"uml\" for a UML model (class diagrams, state machines, sequences) that can generate code, or \"board\" (default) for infinite mockups/notes. Set parent_canvas_id when creating a drill-down subgraph canvas. The canvas is created in the session's workspace unless `session` says otherwise.",
            input_schema: schema(
                json!({
                    "name": { "type": "string" },
                    "mode": { "type": "string", "enum": ["board", "diagram", "ui", "uml"], "description": "Canvas interaction mode (\"board\", \"diagram\", \"ui\" or \"uml\")" },
                    "parent_canvas_id": { "type": "string", "description": "Optional parent canvas id for breadcrumb navigation when drilling into a subgraph." },
                    "session": cp["session"]
                }),
                &["name"],
            ),
        },
        ToolSpec {
            name: "set_canvas_mode",
            description: "Switch a canvas between \"board\", \"diagram\", \"ui\" (non-infinite dockable workspace) and \"uml\" (UML model), and optionally define guided walkthrough `flows` (sequences of node_ids with captions that users can step through in Diagram mode).",
            input_schema: merge_props(&[&cp, &json!({
                "mode": { "type": "string", "enum": ["board", "diagram", "ui", "uml"] },
                "flows": {
                    "type": "array",
                    "description": "Optional interactive walkthrough flows across nodes in Diagram mode.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "steps": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "node_id": { "type": "string" },
                                        "caption": { "type": "string" },
                                        "edges": { "type": "array", "items": { "type": "string" } }
                                    },
                                    "required": ["node_id", "caption"]
                                }
                            }
                        },
                        "required": ["name", "steps"]
                    }
                }
            })]),
        },
        ToolSpec {
            name: "get_canvas",
            description: "Read a canvas: mode, flows, every item's id, type, title, author, position/size and a short content preview, plus arrows. Items with author \"user\" were added by the human — treat their notes as feedback/requests. viewer.focusedNodeId is the board the user currently has in focus (what they are looking at), or null. Use get_node for full content.",
            input_schema: merge_props(&[&cp]),
        },
        ToolSpec {
            name: "link_canvases",
            description: "Link two canvases as related. Links are symmetric and idempotent; related canvases appear in a dock in the UI and can be opened from there. Use this to keep satellite canvases discoverable without forcing a parent/child hierarchy.",
            input_schema: schema(
                json!({
                    "canvas": { "type": "string", "description": "First canvas id (default \"main\")." },
                    "linked_canvas": { "type": "string", "description": "The other canvas id to relate it to." }
                }),
                &["linked_canvas"],
            ),
        },
        ToolSpec {
            name: "unlink_canvases",
            description: "Remove a related-canvas link (symmetric, like link_canvases).",
            input_schema: schema(
                json!({
                    "canvas": { "type": "string", "description": "First canvas id (default \"main\")." },
                    "linked_canvas": { "type": "string", "description": "The other canvas id to unlink." }
                }),
                &["linked_canvas"],
            ),
        },
        ToolSpec {
            name: "focus",
            description: "Pan the user's open canvas view to an item (or the whole canvas) to draw their attention to it.",
            input_schema: merge_props(&[&json!({ "node_id": { "type": "string" } }), &cp]),
        },
    ]
}

#[allow(clippy::too_many_lines)]
pub(super) async fn run(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Vec<ContentBlock>, String>> {
    match name {
        "list_canvases" => Some(list_canvases(client, args, session).await),
        "create_canvas" => Some(create_canvas(client, args, session).await),
        "set_canvas_mode" => Some(set_canvas_mode(client, args, session).await),
        "get_canvas" => Some(get_canvas(client, args, session).await),
        "link_canvases" => Some(link_canvases(client, args, session).await),
        "unlink_canvases" => Some(unlink_canvases(client, args, session).await),
        "focus" => Some(focus(client, args, session).await),
        _ => None,
    }
}

async fn list_canvases(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let all = args.get("all_sessions").and_then(Value::as_bool) == Some(true);
    let query_sess = if all { "*" } else { session.unwrap_or("") };
    let list = client
        .api(
            "GET",
            &format!("/api/canvases?session={}", url_encode(query_sess)),
            None,
        )
        .await?;
    let arr = list.as_array().cloned().unwrap_or_default();
    let where_str = if all {
        "any session".to_owned()
    } else if let Some(s) = session {
        format!("session \"{s}\"")
    } else {
        "the default workspace".to_owned()
    };
    if arr.is_empty() {
        let target = if session.is_some() {
            "this session's main canvas"
        } else {
            "\"main\""
        };
        return text_block(format!(
            "No canvases in {where_str} yet. Creating anything targets {target}. UI: {}",
            client.view_url(None, None, session)
        ));
    }
    let lines: Vec<String> = arr
        .iter()
        .map(|c| {
            let id = str_of(c, "id");
            let cname = str_of(c, "name");
            let mode = c.get("mode").and_then(Value::as_str).unwrap_or("board");
            let nodes = c.get("nodes").and_then(Value::as_u64).unwrap_or(0);
            let updated = str_of(c, "updatedAt");
            let links: Vec<&str> = c
                .get("links")
                .and_then(Value::as_array)
                .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
            let related = if links.is_empty() {
                String::new()
            } else {
                format!(", related: {}", links.join(", "))
            };
            let sess = if all {
                format!(
                    ", session={}",
                    c.get("session")
                        .and_then(Value::as_str)
                        .unwrap_or("(default)")
                )
            } else {
                String::new()
            };
            format!(
                "- {id} (\"{cname}\", mode={mode}) — {nodes} items, updated {updated}{sess}{related}"
            )
        })
        .collect();
    text_block(format!(
        "{}\nSession: {}\nUI: {}",
        lines.join("\n"),
        session.unwrap_or("(default workspace)"),
        client.view_url(None, None, session)
    ))
}

async fn create_canvas(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let cname = req_str(args, "name")?;
    let c = client
        .api(
            "POST",
            "/api/canvases",
            Some(json!({
                "name": cname,
                "mode": args.get("mode"),
                "parentCanvasId": args.get("parent_canvas_id"),
                "session": session,
            })),
        )
        .await?;
    let id = str_of(&c, "id");
    let mode = c.get("mode").and_then(Value::as_str).unwrap_or("board");
    let sess_out = c.get("session").and_then(Value::as_str);
    let sess_note = sess_out.map_or_else(String::new, |s| format!(" in session \"{s}\""));
    text_block(format!(
        "Created canvas id=\"{id}\" mode=\"{mode}\"{sess_note}. View: {}",
        client.view_url(Some(id), None, sess_out)
    ))
}

async fn set_canvas_mode(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let flows = args.get("flows").and_then(Value::as_array).map(|arr| {
        arr.iter()
            .map(|f| {
                let steps: Vec<Value> = f
                    .get("steps")
                    .and_then(Value::as_array)
                    .map_or_default(|sarr| {
                        sarr.iter()
                            .map(|s| {
                                let nid = s
                                    .get("node_id")
                                    .or_else(|| s.get("nodeId"))
                                    .cloned()
                                    .unwrap_or(Value::Null);
                                let cap = s.get("caption").and_then(Value::as_str).unwrap_or("");
                                let mut obj = json!({ "nodeId": nid, "caption": cap });
                                if let Some(edges) = s.get("edges").filter(|e| e.is_array())
                                    && let Some(map) = obj.as_object_mut()
                                {
                                    map.insert("edges".to_owned(), edges.clone());
                                }
                                obj
                            })
                            .collect()
                    });
                json!({ "name": f.get("name"), "steps": steps })
            })
            .collect::<Vec<_>>()
    });
    let c = client
        .api(
            "PATCH",
            &format!("/api/canvases/{}", url_encode(&canvas)),
            Some(json!({ "mode": args.get("mode"), "flows": flows })),
        )
        .await?;
    let cid = str_of(&c, "id");
    let mode = c.get("mode").and_then(Value::as_str).unwrap_or("board");
    let flow_count = c.get("flows").and_then(Value::as_array).map_or(0, Vec::len);
    let csess = c.get("session").and_then(Value::as_str);
    text_block(format!(
        "Updated canvas \"{cid}\" (mode={mode}, flows={flow_count}). View: {}",
        client.view_url(Some(cid), None, csess)
    ))
}

async fn get_canvas(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let c = client
        .api(
            "GET",
            &format!("/api/canvases/{}", url_encode(&canvas)),
            None,
        )
        .await?;
    let nodes: Vec<Value> = c
        .get("nodes")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .map(|n| {
                    let content = n.get("content").and_then(Value::as_str).unwrap_or("");
                    let preview = if content.chars().count() > 240 {
                        let head: String = content.chars().take(240).collect();
                        format!("{head}…")
                    } else {
                        content.to_owned()
                    };
                    let versions = n
                        .get("history")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len)
                        + 1;
                    let mut obj = serde_json::Map::new();
                    for k in [
                        "id",
                        "type",
                        "title",
                        "group",
                        "subtitle",
                        "meta",
                        "parentId",
                        "subCanvasId",
                        "author",
                        "x",
                        "y",
                        "w",
                        "h",
                    ] {
                        if let Some(v) = n.get(k)
                            && !v.is_null()
                        {
                            obj.insert(k.to_owned(), v.clone());
                        }
                    }
                    if n.get("collapsed").and_then(Value::as_bool) == Some(true) {
                        obj.insert("collapsed".to_owned(), Value::Bool(true));
                    }
                    if let Some(st) = n.get("state")
                        && !st.is_null()
                    {
                        obj.insert("state".to_owned(), preview_state(st));
                    }
                    obj.insert("versions".to_owned(), json!(versions));
                    obj.insert("preview".to_owned(), Value::String(preview));
                    Value::Object(obj)
                })
                .collect()
        });
    let cid = str_of(&c, "id");
    let csess = c.get("session").and_then(Value::as_str);
    let mut out = json!({
        "id": cid,
        "name": c.get("name"),
        "mode": c.get("mode").and_then(Value::as_str).unwrap_or("board"),
        "session": c.get("session").cloned().unwrap_or(Value::Null),
        "flows": c.get("flows").cloned().unwrap_or_else(|| json!([])),
        "links": c.get("links").cloned().unwrap_or_else(|| json!([])),
        "viewer": c.get("viewer").cloned().unwrap_or(Value::Null),
        "url": client.view_url(Some(cid), None, csess),
        "nodes": nodes,
        "edges": c.get("edges").cloned().unwrap_or_else(|| json!([])),
    });
    if let Some(map) = out.as_object_mut() {
        if let Some(pid) = c.get("parentCanvasId").filter(|v| !v.is_null()) {
            map.insert("parentCanvasId".to_owned(), pid.clone());
        }
        if let Some(shared) = c.get("shared").and_then(Value::as_object)
            && !shared.is_empty()
        {
            map.insert(
                "shared".to_owned(),
                preview_state(&Value::Object(shared.clone())),
            );
        }
    }
    text_block(serde_json::to_string_pretty(&out).unwrap_or_default())
}

async fn link_canvases(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let cid = client.resolve_canvas(args, session).await?;
    let to = req_str(args, "linked_canvas")?;
    let r = client
        .api(
            "POST",
            &format!("/api/canvases/{}/links", url_encode(&cid)),
            Some(json!({ "to": to })),
        )
        .await?;
    text_block(format!(
        "Linked \"{}\" ({}) ↔ \"{}\" ({}).",
        str_of(&r["canvas"], "name"),
        str_of(&r["canvas"], "id"),
        str_of(&r["linked"], "name"),
        str_of(&r["linked"], "id"),
    ))
}

async fn unlink_canvases(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let cid = client.resolve_canvas(args, session).await?;
    let to = req_str(args, "linked_canvas")?;
    let r = client
        .api(
            "DELETE",
            &format!(
                "/api/canvases/{}/links/{}",
                url_encode(&cid),
                url_encode(&to)
            ),
            None,
        )
        .await?;
    text_block(format!(
        "Unlinked \"{}\" ({}) ↔ \"{}\" ({}).",
        str_of(&r["canvas"], "name"),
        str_of(&r["canvas"], "id"),
        str_of(&r["linked"], "name"),
        str_of(&r["linked"], "id"),
    ))
}

async fn focus(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let mut canvas = client.resolve_canvas(args, session).await?;
    let node_id = args.get("node_id").and_then(Value::as_str);
    if let Some(nid) = node_id {
        let n = client
            .api("GET", &format!("/api/nodes/{}", url_encode(nid)), None)
            .await?;
        if let Some(cid) = n.get("canvasId").and_then(Value::as_str) {
            cid.clone_into(&mut canvas);
        }
    }
    let r = client
        .api(
            "POST",
            &format!("/api/canvases/{}/focus", url_encode(&canvas)),
            Some(json!({ "nodeId": node_id })),
        )
        .await?;
    let viewers = r["viewers"].as_u64().unwrap_or(0);
    if viewers > 0 {
        text_block(format!("Focused {viewers} open view(s)."))
    } else {
        text_block(format!(
            "Nobody has the canvas open. Ask the user to open {}",
            client.view_url(Some(&canvas), node_id, session)
        ))
    }
}
