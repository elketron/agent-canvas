//! Stdio JSON-RPC 2.0 MCP server for `agent-canvas`.
//!
//! Talks to `canvas-server` over HTTP/SSE, auto-starting it in the background when needed, and
//! forwards live UI events and annotation batches as `notifications/composer/event`.

pub mod client;
pub mod tools;

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

pub use client::{McpClient, McpConfig};
use tools::{run_tool, tool_specs};

/// Run the stdio JSON-RPC 2.0 loop until EOF.
///
/// # Errors
///
/// Returns IO errors reading stdin.
pub async fn run_stdio(config: McpConfig) -> std::io::Result<()> {
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Value>();
    let client = McpClient::new(config, out_tx);

    let writer_task = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(msg) = out_rx.recv().await {
            if let Ok(mut line) = serde_json::to_string(&msg) {
                line.push('\n');
                if stdout.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stdout.flush().await;
            }
        }
    });

    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let follower_started: Arc<std::sync::OnceLock<tokio::task::JoinHandle<()>>> =
        Arc::new(std::sync::OnceLock::new());
    let mut in_flight = tokio::task::JoinSet::new();

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = if let Ok(v) = serde_json::from_str(&line) {
            v
        } else {
            client.send(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": "parse error" },
            }));
            continue;
        };

        let Some(id) = msg.get("id").cloned().filter(|v| !v.is_null()) else {
            continue;
        };
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        let c = client.clone();
        let once = Arc::clone(&follower_started);
        in_flight.spawn(async move {
            let reply = handle_request(&c, &once, id.clone(), &method, &params).await;
            c.send(reply);
        });
    }

    while in_flight.join_next().await.is_some() {}
    if let Some(handle) = follower_started.get() {
        handle.abort();
    }
    drop(client);
    let _ = writer_task.await;
    Ok(())
}

/// Handle a single JSON-RPC 2.0 request and return its response payload.
pub async fn handle_request(
    client: &McpClient,
    follower_started: &std::sync::OnceLock<tokio::task::JoinHandle<()>>,
    id: Value,
    method: &str,
    params: &Value,
) -> Value {
    match method {
        "initialize" => {
            let c = client.clone();
            tokio::spawn(async move {
                if let Err(err) = c.ensure_server().await {
                    tracing::warn!(%err, "background canvas-server check failed");
                }
            });
            let _ = follower_started.get_or_init(|| client.spawn_event_follower());
            let proto = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18");
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": proto,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "agent-canvas", "version": "0.1.0" },
                    "instructions": instructions(client.base_url()),
                }
            })
        }
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tool_specs() }
        }),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if !tool_specs().iter().any(|t| t.name == tool_name) {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": format!("unknown tool {tool_name}") },
                });
            }
            let (args, session) = client.resolve_session(params).await;
            match run_tool(client, tool_name, &args, session.as_deref()).await {
                Ok(content) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "content": content },
                }),
                Err(msg) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": format!("Error: {msg}") }],
                        "isError": true,
                    },
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("method not found: {method}") },
        }),
    }
}

fn instructions(base: &str) -> String {
    format!(
        "Agent Canvas: a shared canvas the user watches live ({base}) with four modes: board, diagram, ui, and uml.\n\
Use it whenever a picture or live control beats prose:\n\
- Interactive UIs (dockable workspace): create_canvas with mode=\"ui\" for a non-infinite workspace where boards dock into resizable splits and tabs. Use create_ui to build real app boards whose logic runs live and talks back — persistent state via canvas.state, and user actions via canvas.emit, which you read with get_ui_events. Push data into a running UI with set_ui_state. Boards on one canvas share state through canvas.shared (the agent writes it with set_shared_state and reads it with get_shared_state), so several boards can work as one app. Best for controls the human will actually use: settings panels, calculators, filters, approval gates, dashboards, small tools. Read get_ui_events when the user says they \"tried it\" / \"picked one\" / \"filled it in\". Under a host that understands notifications/composer/event (composer), what the user does in a UI card also reaches you unasked, as a notice.\n\
- Interactive click-through diagrams (repo maps, system architectures): create_canvas with mode=\"diagram\", add connected nodes via create_card + connect, wrap related nodes into collapsible subgraphs with create_group(children=[...]), link deeper drill-down canvases via sub_canvas_id, and optionally attach guided walkthroughs via set_canvas_mode(flows).\n\
- UI mockups & workflows: mode=\"board\" (infinite canvas) with create_html_board (rendered live), create_diagram (Mermaid), and create_note (annotations).\n\
- Annotations: in Annotate mode the user pins comments and draws on the canvas, then presses \"Send to agent\" — you get a notice. Read the marks with get_annotations (include_image: true gives you a picture of the marked area with the marks on it), do what they ask, then call resolve_annotations with a short reply so the user sees it is done.\n\
- UML models (class diagrams, state machines, sequence diagrams): create_canvas with mode=\"uml\", then uml_class, uml_relation, uml_state, uml_transition, uml_sequence, uml_message and uml_fragment build the model (uml_remove takes elements out); read it back with get_uml and turn it into code with uml_generate_code (TypeScript or Python). The user sees the diagrams live and can drag the boxes around.\n\
- Peer canvases: link_canvases relates two canvases laterally (shown in the ⧉ dock in the UI), while sub_canvas_id is for parent/child drill-down.\n\
- Sessions: every tool call works in the workspace of the calling session (its id comes from the host, or pass `session`); canvases of different sessions never mix, and the \"View:\" URL you get back carries ?session=<id> so the user opens the right workspace. list_canvases with all_sessions: true shows every workspace.\n\
- Portable snapshots: export_bundle writes a canvas and everything connected to it as one .acanvas file (a zip); import_bundle opens one as new canvases. The user has ⤓/⤒ buttons for the same thing. save_canvases_to_folder / load_canvases_from_folder still handle loose .canvas.json files.\n\
- Visual QA: call screenshot (by canvas or node_id) to inspect rendered mockups and diagrams as a PNG image.\n\
Before reworking a canvas, call get_canvas: notes with author \"user\" are the human's feedback, and viewer.focusedNodeId is the board they are looking at right now.\n\
Prefer one canvas per project/topic (create_canvas), and tell the user the view URL."
    )
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use canvas_server::{CanvasAppState, ServerConfig, build_router};
    use serde_json::{Value, json};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    use super::{McpClient, McpConfig, handle_request};

    #[tokio::test]
    async fn mcp_initialize_list_and_session_scoped_tool_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");

        let state = CanvasAppState::open(ServerConfig {
            data_dir: tmp.path().join("canvases"),
            events_file: tmp.path().join("ui-events.json"),
            cache_dir: tmp.path().join("cache"),
            root_dir: tmp.path().to_path_buf(),
            base_url: base_url.clone(),
        })
        .unwrap();
        let router = build_router(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        let (tx, _rx) = mpsc::unbounded_channel();
        let client = McpClient::new(
            McpConfig {
                base_url,
                explicit_url: true,
                root_dir: tmp.path().to_path_buf(),
                env_session: None,
            },
            tx,
        );
        let once = OnceLock::new();

        let init = handle_request(&client, &once, json!(1), "initialize", &json!({})).await;
        assert_eq!(init["result"]["serverInfo"]["name"], "agent-canvas");

        let list = handle_request(&client, &once, json!(2), "tools/list", &json!({})).await;
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 39);

        let call1 = handle_request(
            &client,
            &once,
            json!(3),
            "tools/call",
            &json!({
                "name": "create_canvas",
                "arguments": { "name": "Arch", "mode": "diagram" },
                "_meta": { "ai.opencode/sessionID": "ses_alpha" }
            }),
        )
        .await;
        let text1 = call1["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text1.contains("ses-alpha-arch"));

        let call2 = handle_request(
            &client,
            &once,
            json!(4),
            "tools/call",
            &json!({
                "name": "create_note",
                "arguments": { "canvas": "ses-alpha-arch", "text": "hello rust" },
                "_meta": { "composer/session": "ses_alpha" }
            }),
        )
        .await;
        assert_ne!(call2["result"]["isError"], Value::Bool(true));

        let call3 = handle_request(
            &client,
            &once,
            json!(5),
            "tools/call",
            &json!({
                "name": "get_canvas",
                "arguments": { "canvas": "ses-alpha-arch" },
                "_meta": { "composer/session": "ses_alpha" }
            }),
        )
        .await;
        let canvas_json: Value =
            serde_json::from_str(call3["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(canvas_json["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(canvas_json["nodes"][0]["preview"], "hello rust");
    }
}
