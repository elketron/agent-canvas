//! Interactive UI state, shared canvas state, and UI event log MCP tools.

use serde_json::{Value, json};

use super::{
    ContentBlock, ToolSpec, canvas_prop, merge_props, schema_from_merged, str_of, text_block,
    url_encode,
};
use crate::client::McpClient;

pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    vec![
        ToolSpec {
            name: "set_ui_state",
            description: "Push new state into a live HTML app/UI node (created with create_ui). The running app receives it immediately via canvas.on('state', …) and it is stored with the node. Use `merge: true` to shallow-merge into the existing object, or omit it to replace the whole state. Pass state: null to clear.",
            input_schema: merge_props(&[&json!({
                "node_id": { "type": "string" },
                "id": { "type": "string", "description": "Alias for node_id" },
                "state": { "description": "Any JSON value (object, array, string…). null clears it." },
                "merge": { "type": "boolean", "description": "Shallow-merge into the current object state instead of replacing." }
            })]),
        },
        ToolSpec {
            name: "set_shared_state",
            description: "Write keys of a canvas's shared state: the store every UI board on that canvas reads with canvas.shared and watches with canvas.shared.on(key). Boards see the change live. A value of null removes its key; replace: true removes every key not given. Keys are strings (namespace them, e.g. 'filters.region').",
            input_schema: schema_from_merged(
                &[
                    &cp,
                    &json!({
                        "values": { "type": "object", "description": "key → JSON value; null removes the key." },
                        "replace": { "type": "boolean", "description": "Remove every key not in `values` (default false: only the given keys change)." }
                    }),
                ],
                &["values"],
            ),
        },
        ToolSpec {
            name: "get_shared_state",
            description: "Read a canvas's shared state (what its UI boards share through canvas.shared): every key, or only the keys asked for. This is where boards keep what the user picked, typed or filtered, so read it when the user says they set something up.",
            input_schema: merge_props(&[
                &cp,
                &json!({
                    "keys": { "type": "array", "items": { "type": "string" }, "description": "Only these keys (default: all)." }
                }),
            ]),
        },
        ToolSpec {
            name: "get_ui_events",
            description: "Read the actions people took inside interactive canvas UIs (canvas.emit from create_ui apps), oldest first: type, payload, node and timestamp. This is how you learn what the user clicked, typed or submitted — e.g. 'user chose plan=pro seats=25'. Filter by canvas or node; `since` returns only events newer than that event id; `clear: true` consumes the returned events so they aren't read twice.",
            input_schema: merge_props(&[&json!({
                "canvas": { "type": "string", "description": "Only events from this canvas (default: all canvases)." },
                "node_id": { "type": "string", "description": "Only events from this UI node." },
                "id": { "type": "string", "description": "Alias for node_id" },
                "since": { "type": "number", "description": "Only events with id greater than this (use the last id you saw)." },
                "limit": { "type": "number", "description": "Max events to return (default 50, max 200)." },
                "clear": { "type": "boolean", "description": "Remove the returned events from the log." }
            })]),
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
        "set_ui_state" => Some(set_ui_state(client, args, session).await),
        "set_shared_state" => Some(set_shared_state(client, args, session).await),
        "get_shared_state" => Some(get_shared_state(client, args, session).await),
        "get_ui_events" => Some(get_ui_events(client, args).await),
        _ => None,
    }
}

async fn set_ui_state(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let id = args
        .get("node_id")
        .or_else(|| args.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| "node_id (or id) is required".to_owned())?;
    let enc_id = url_encode(id);
    let mut next_state = args.get("state").cloned().unwrap_or(Value::Null);
    if args.get("merge").and_then(Value::as_bool) == Some(true)
        && let Some(patch_obj) = next_state.as_object().cloned()
    {
        let cur = client
            .api("GET", &format!("/api/nodes/{enc_id}"), None)
            .await?;
        let mut merged = cur
            .get("state")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (k, v) in patch_obj {
            merged.insert(k, v);
        }
        next_state = Value::Object(merged);
    }
    let n = client
        .api(
            "PATCH",
            &format!("/api/nodes/{enc_id}"),
            Some(json!({ "state": next_state })),
        )
        .await?;
    let size = serde_json::to_string(&n["state"]).map_or(4, |s| s.len());
    let cid = str_of(&n, "canvasId");
    let nid = str_of(&n, "id");
    text_block(format!(
        "Set state on \"{}\" ({nid}) — {size} bytes. View: {}",
        str_of(&n, "title"),
        client.view_url(Some(cid), Some(nid), session)
    ))
}

async fn set_shared_state(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let values = args.get("values").cloned().unwrap_or_else(|| json!({}));
    let replace = args.get("replace").and_then(Value::as_bool) == Some(true);
    let r = client
        .api(
            "PATCH",
            &format!("/api/canvases/{}/shared", url_encode(&canvas)),
            Some(json!({ "values": values, "replace": replace })),
        )
        .await?;
    let set_keys: Vec<&str> = r["values"]
        .as_object()
        .map_or_default(|o| o.keys().map(String::as_str).collect());
    let removed: Vec<&str> = r["deleted"]
        .as_array()
        .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
    let rev = r["rev"].as_u64().unwrap_or(0);
    if set_keys.is_empty() && removed.is_empty() {
        return text_block(format!(
            "Shared state of \"{canvas}\" already had those values (rev {rev})."
        ));
    }
    let set_part = if set_keys.is_empty() {
        String::new()
    } else {
        format!("; set {}", set_keys.join(", "))
    };
    let rem_part = if removed.is_empty() {
        String::new()
    } else {
        format!("; removed {}", removed.join(", "))
    };
    text_block(format!(
        "Shared state of \"{canvas}\" is now rev {rev}{set_part}{rem_part}."
    ))
}

async fn get_shared_state(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let r = client
        .api(
            "GET",
            &format!("/api/canvases/{}/shared", url_encode(&canvas)),
            None,
        )
        .await?;
    let mut values = r.get("values").cloned().unwrap_or_else(|| json!({}));
    if let Some(keys) = args.get("keys").and_then(Value::as_array)
        && !keys.is_empty()
        && let Some(src) = values.as_object()
    {
        let mut filtered = serde_json::Map::new();
        for k in keys.iter().filter_map(Value::as_str) {
            if let Some(v) = src.get(k) {
                filtered.insert(k.to_owned(), v.clone());
            }
        }
        values = Value::Object(filtered);
    }
    text_block(
        serde_json::to_string_pretty(&json!({
            "canvas": canvas,
            "rev": r["rev"],
            "values": values,
        }))
        .unwrap_or_default(),
    )
}

async fn get_ui_events(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let mut pairs = Vec::new();
    if let Some(c) = args.get("canvas").and_then(Value::as_str) {
        pairs.push(format!("canvas={}", url_encode(c)));
    }
    if let Some(n) = args
        .get("node_id")
        .or_else(|| args.get("id"))
        .and_then(Value::as_str)
    {
        pairs.push(format!("node={}", url_encode(n)));
    }
    if let Some(s) = args.get("since").and_then(Value::as_u64) {
        pairs.push(format!("since={s}"));
    }
    if let Some(l) = args.get("limit").and_then(Value::as_u64) {
        pairs.push(format!("limit={l}"));
    }
    if args.get("clear").and_then(Value::as_bool) == Some(true) {
        pairs.push("clear=1".to_owned());
    }
    let qs = if pairs.is_empty() {
        String::new()
    } else {
        format!("?{}", pairs.join("&"))
    };
    let list = client
        .api("GET", &format!("/api/ui-events{qs}"), None)
        .await?;
    let arr = list.as_array().cloned().unwrap_or_default();
    if arr.is_empty() {
        return text_block(match args.get("since").and_then(Value::as_u64) {
            Some(since) => format!("No new UI events since #{since}."),
            None => "No UI events yet.".to_owned(),
        });
    }
    let lines: Vec<String> = arr
        .iter()
        .map(|e| {
            format!(
                "#{} {} canvas={} node={} type={} payload={}",
                e["id"],
                str_of(e, "at"),
                str_of(e, "canvasId"),
                str_of(e, "nodeId"),
                str_of(e, "type"),
                serde_json::to_string(&e["payload"]).unwrap_or_default()
            )
        })
        .collect();
    text_block(format!("{} event(s):\n{}", lines.len(), lines.join("\n")))
}
