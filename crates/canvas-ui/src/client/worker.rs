//! Background Tokio HTTP/WebSocket client for [`crate::CanvasAppView`].

use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::{fs::{OpenOptions, create_dir_all}, path::{Path, PathBuf}, process::Stdio};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::Duration;

use canvas_core::{Annotation, BoardEntry, Canvas, CanvasSummary, Edge, Node};
#[cfg(not(target_arch = "wasm32"))]
use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use tokio::process::Command;
use tokio::sync::mpsc as tokio_mpsc;
#[cfg(not(target_arch = "wasm32"))]
use tokio_tungstenite::tungstenite::Message as WsMessage;

use super::{BackendCommand, BackendUpdate, ClientConfig, WireServerEvent, url_encode};
use crate::values::ServerUrl;

/// Handle to the background HTTP + WebSocket client talking to `canvas-server`.
pub struct BackendClient {
    cmd_tx: tokio_mpsc::UnboundedSender<BackendCommand>,
    upd_rx: std_mpsc::Receiver<BackendUpdate>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    server_url: Option<ServerUrl>,
}

impl fmt::Debug for BackendClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackendClient")
            .field("server_url", &self.server_url)
            .finish_non_exhaustive()
    }
}

impl BackendClient {
    /// Spawn the background Tokio runtime, auto-starting `canvas-server` if configured.
    ///
    /// # Errors
    ///
    /// Returns an error if the Tokio runtime cannot be built.
    pub fn start(config: ClientConfig) -> anyhow::Result<Self> {
        let (cmd_tx, cmd_rx) = tokio_mpsc::unbounded_channel();
        let (upd_tx, upd_rx) = std_mpsc::channel();
        let repaint_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let repaint_clone = Arc::clone(&repaint_ctx);
        let server_url = config.server_url.clone();

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(run_worker(config, cmd_rx, upd_tx, repaint_clone));
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new()
            .name("canvas-ui-net".to_owned())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .worker_threads(2)
                    .build()
                else {
                    return;
                };
                rt.block_on(run_worker(config, cmd_rx, upd_tx, repaint_clone));
            })?;

        Ok(Self {
            cmd_tx,
            upd_rx,
            repaint_ctx,
            server_url: Some(server_url),
        })
    }

    /// Local commands are drained by the exported workspace, without a network worker.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn offline() -> (Self, tokio_mpsc::UnboundedReceiver<BackendCommand>) {
        let (cmd_tx, commands) = tokio_mpsc::unbounded_channel();
        let (_, upd_rx) = std_mpsc::channel();
        (Self {
            cmd_tx,
            upd_rx,
            repaint_ctx: Arc::default(),
            server_url: None,
        }, commands)
    }

    /// Attach the `egui::Context` so background updates wake the UI immediately.
    pub fn bind_context(&self, ctx: &egui::Context) {
        if let Ok(mut guard) = self.repaint_ctx.lock()
            && guard.is_none()
        {
            *guard = Some(ctx.clone());
        }
    }

    /// Server base URL.
    #[must_use]
    pub fn server_url(&self) -> Option<&ServerUrl> {
        self.server_url.as_ref()
    }

    /// Send a command to the background worker.
    pub fn send(&self, cmd: BackendCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Drain all pending updates received from the server.
    #[must_use]
    pub fn drain_updates(&self) -> Vec<BackendUpdate> {
        let mut out = Vec::new();
        while let Ok(upd) = self.upd_rx.try_recv() {
            out.push(upd);
        }
        out
    }
}

fn push_update(
    upd_tx: &std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
    upd: BackendUpdate,
) {
    let _ = upd_tx.send(upd);
    if let Ok(guard) = repaint_ctx.lock()
        && let Some(ctx) = guard.as_ref()
    {
        ctx.request_repaint();
    }
}

#[allow(clippy::too_many_lines)]
async fn run_worker(
    config: ClientConfig,
    cmd_rx: tokio_mpsc::UnboundedReceiver<BackendCommand>,
    upd_tx: std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    let http = reqwest::Client::new();
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(err) = ensure_server(&http, &config).await {
        push_update(
            &upd_tx,
            &repaint_ctx,
            BackendUpdate::Toast {
                message: err,
                is_error: true,
            },
        );
    }

    // Channel from command handler -> active WS sender for ViewerFocus frames.
    let (ws_out_tx, ws_out_rx) = tokio_mpsc::unbounded_channel::<String>();
    #[cfg(target_arch = "wasm32")]
    let _events = {
        // A closed channel selects the HTTP fallback for outgoing viewer focus.
        drop(ws_out_rx);
        browser_events(upd_tx.clone(), repaint_ctx.clone())
    };
    #[cfg(not(target_arch = "wasm32"))]
    follow_socket(config.server_url.ws_url(), ws_out_rx, upd_tx.clone(), repaint_ctx.clone());
    run_commands(config, cmd_rx, upd_tx, repaint_ctx, http, ws_out_tx).await;
}

#[cfg(not(target_arch = "wasm32"))]
fn follow_socket(
    ws_url: String,
    mut ws_out_rx: tokio_mpsc::UnboundedReceiver<String>,
    upd_ws: std_mpsc::Sender<BackendUpdate>,
    rep_ws: Arc<Mutex<Option<egui::Context>>>,
) {
    tokio::spawn(async move {
        loop {
            match tokio_tungstenite::connect_async(&ws_url).await {
                Ok((stream, _)) => {
                    push_update(
                        &upd_ws,
                        &rep_ws,
                        BackendUpdate::Connection {
                            live: true,
                            boot_id: None,
                        },
                    );
                    let (mut sink, mut source) = stream.split();
                    loop {
                        tokio::select! {
                            Some(out_msg) = ws_out_rx.recv() => {
                                if sink.send(WsMessage::Text(out_msg.into())).await.is_err() {
                                    break;
                                }
                            }
                            msg = source.next() => {
                                match msg {
                                    Some(Ok(WsMessage::Text(text))) => {
                                        if let Ok(ev) = serde_json::from_str::<WireServerEvent>(&text) {
                                            if let WireServerEvent::Hello { ref boot_id } = ev {
                                                push_update(
                                                    &upd_ws,
                                                    &rep_ws,
                                                    BackendUpdate::Connection {
                                                        live: true,
                                                        boot_id: Some(boot_id.clone()),
                                                    },
                                                );
                                            }
                                            push_update(&upd_ws, &rep_ws, BackendUpdate::WsEvent(ev));
                                        }
                                    }
                                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                                    _ => {}
                                }
                            }
                        }
                    }
                    push_update(
                        &upd_ws,
                        &rep_ws,
                        BackendUpdate::Connection {
                            live: false,
                            boot_id: None,
                        },
                    );
                }
                Err(_) => {
                    push_update(
                        &upd_ws,
                        &rep_ws,
                        BackendUpdate::Connection {
                            live: false,
                            boot_id: None,
                        },
                    );
                }
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    });

}

#[cfg(target_arch = "wasm32")]
fn browser_events(
    updates: std_mpsc::Sender<BackendUpdate>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
) -> Option<web_sys::EventSource> {
    use wasm_bindgen::{JsCast, closure::Closure};
    let source = web_sys::EventSource::new("/api/events").ok()?;
    let tx = updates.clone();
    let repaint = ctx.clone();
    let message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |msg: web_sys::MessageEvent| {
        if let Some(text) = msg.data().as_string()
            && let Ok(event) = serde_json::from_str::<WireServerEvent>(&text)
        {
            if let WireServerEvent::Hello { boot_id } = &event {
                push_update(&tx, &repaint, BackendUpdate::Connection { live: true, boot_id: Some(boot_id.clone()) });
            }
            push_update(&tx, &repaint, BackendUpdate::WsEvent(event));
        }
    });
    source.set_onmessage(Some(message.into_js_value().unchecked_ref()));
    let error = Closure::<dyn FnMut()>::new(move || {
        push_update(&updates, &ctx, BackendUpdate::Connection { live: false, boot_id: None });
    });
    source.set_onerror(Some(error.into_js_value().unchecked_ref()));
    Some(source)
}

async fn run_commands(
    config: ClientConfig,
    mut cmd_rx: tokio_mpsc::UnboundedReceiver<BackendCommand>,
    upd_tx: std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    http: reqwest::Client,
    ws_out_tx: tokio_mpsc::UnboundedSender<String>,
) {
    // Initial startup load.
    let init_session = config.initial_session.clone().unwrap_or_default();
    if let Some(cid) = config.initial_canvas.clone() {
        handle_command(
            &http,
            &config.server_url,
            &ws_out_tx,
            &upd_tx,
            &repaint_ctx,
            BackendCommand::LoadCanvas {
                id: cid,
                focus_node: None,
            },
        )
        .await;
    } else {
        handle_command(
            &http,
            &config.server_url,
            &ws_out_tx,
            &upd_tx,
            &repaint_ctx,
            BackendCommand::OpenDefaultCanvas {
                session: init_session.clone(),
            },
        )
        .await;
    }
    handle_command(
        &http,
        &config.server_url,
        &ws_out_tx,
        &upd_tx,
        &repaint_ctx,
        BackendCommand::ListCanvases {
            session: config.browse_scope(),
        },
    )
    .await;

    let texture_slots = Arc::new(tokio::sync::Semaphore::new(4));
    while let Some(cmd) = cmd_rx.recv().await {
        let http_c = http.clone();
        let url_c = config.server_url.clone();
        let ws_c = ws_out_tx.clone();
        let upd_c = upd_tx.clone();
        let rep_c = Arc::clone(&repaint_ctx);
        let texture_slots = Arc::clone(&texture_slots);
        let task = async move {
            let _slot = if matches!(cmd, BackendCommand::FetchTexture { .. }) {
                texture_slots.acquire().await.ok()
            } else {
                None
            };
            handle_command(&http_c, &url_c, &ws_c, &upd_c, &rep_c, cmd).await;
        };
        #[cfg(not(target_arch = "wasm32"))]
        tokio::spawn(task);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
    }
}

#[allow(clippy::too_many_lines)]
async fn handle_command(
    http: &reqwest::Client,
    url: &ServerUrl,
    ws_out_tx: &tokio_mpsc::UnboundedSender<String>,
    upd_tx: &std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
    cmd: BackendCommand,
) {
    match cmd {
        BackendCommand::ListCanvases { session } => {
            let qs = if session.is_empty() {
                String::new()
            } else {
                format!("?session={}", url_encode(&session))
            };
            match api_json::<Vec<CanvasSummary>>(http, "GET", &url.http_url(&format!("/api/canvases{qs}")), None).await {
                Ok(list) => push_update(upd_tx, repaint_ctx, BackendUpdate::Canvases(list)),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Failed to list canvases: {err}"), true),
            }
        }
        BackendCommand::OpenDefaultCanvas { session } => {
            let id = if session.is_empty() {
                "main".to_owned()
            } else {
                let path = format!("/api/canvases/default?session={}", url_encode(&session));
                match api_json::<Value>(http, "GET", &url.http_url(&path), None).await {
                    Ok(v) => v.get("id").and_then(Value::as_str).unwrap_or("main").to_owned(),
                    Err(_) => "main".to_owned(),
                }
            };
            load_canvas_and_push(http, url, upd_tx, repaint_ctx, &id, None).await;
        }
        BackendCommand::LoadCanvas { id, focus_node } => {
            load_canvas_and_push(http, url, upd_tx, repaint_ctx, &id, focus_node).await;
        }
        BackendCommand::LoadBoards { session } => {
            let qs = if session.is_empty() {
                String::new()
            } else {
                format!("?session={}", url_encode(&session))
            };
            match api_json::<Vec<BoardEntry>>(http, "GET", &url.http_url(&format!("/api/boards{qs}")), None).await {
                Ok(boards) => push_update(upd_tx, repaint_ctx, BackendUpdate::BoardsLoaded(boards)),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Could not load boards: {err}"), true),
            }
        }
        BackendCommand::CreateCanvas {
            name,
            mode,
            session,
            parent_canvas_id,
            link_from_node_id,
        } => {
            let mut payload = json!({ "name": name, "mode": mode });
            if !session.is_empty() {
                payload["session"] = json!(session);
            }
            if let Some(pid) = parent_canvas_id {
                payload["parentCanvasId"] = json!(pid);
            }
            match api_json::<Canvas>(http, "POST", &url.http_url("/api/canvases"), Some(payload)).await {
                Ok(canvas) => {
                    if let Some(nid) = link_from_node_id {
                        let _ = api_json::<Value>(
                            http,
                            "PATCH",
                            &url.http_url(&format!("/api/nodes/{}", url_encode(&nid))),
                            Some(json!({ "subCanvasId": canvas.id })),
                        )
                        .await;
                    }
                    push_update(upd_tx, repaint_ctx, BackendUpdate::CanvasCreated(Box::new(canvas)));
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Create canvas failed: {err}"), true),
            }
        }
        BackendCommand::PatchCanvas { canvas_id, patch } => {
            let path = format!("/api/canvases/{}", url_encode(&canvas_id));
            if let Err(err) = api_json::<Value>(http, "PATCH", &url.http_url(&path), Some(patch)).await {
                push_toast(upd_tx, repaint_ctx, format!("Update canvas failed: {err}"), true);
            }
        }
        BackendCommand::DeleteCanvas { canvas_id } => {
            let path = format!("/api/canvases/{}", url_encode(&canvas_id));
            match api_json::<Value>(http, "DELETE", &url.http_url(&path), None).await {
                Ok(_) => push_update(upd_tx, repaint_ctx, BackendUpdate::CanvasDeleted(canvas_id)),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Delete canvas failed: {err}"), true),
            }
        }
        BackendCommand::ToggleCanvasLink {
            canvas_id,
            other_id,
            link,
        } => {
            let res = if link {
                api_json::<Value>(
                    http,
                    "POST",
                    &url.http_url(&format!("/api/canvases/{}/links", url_encode(&canvas_id))),
                    Some(json!({ "to": other_id })),
                )
                .await
            } else {
                api_json::<Value>(
                    http,
                    "DELETE",
                    &url.http_url(&format!(
                        "/api/canvases/{}/links/{}",
                        url_encode(&canvas_id),
                        url_encode(&other_id)
                    )),
                    None,
                )
                .await
            };
            match res {
                Ok(v) => {
                    let links = v
                        .get("canvas")
                        .and_then(|c| c.get("links"))
                        .and_then(Value::as_array)
                        .map_or_default(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        });
                    push_update(
                        upd_tx,
                        repaint_ctx,
                        BackendUpdate::CanvasLinksUpdated { canvas_id, links },
                    );
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Could not update link: {err}"), true),
            }
        }
        BackendCommand::SaveBundle { canvas_id, dest, html } => {
            let path = "/api/bundles/save";
            match api_json::<Value>(
                http,
                "POST",
                &url.http_url(path),
                Some(json!({ "canvas": canvas_id, "file": dest, "format": if html {"html"} else {"acanvas"} })),
            )
            .await
            {
                Ok(v) => {
                    let saved = v.get("file").and_then(Value::as_str).unwrap_or("");
                    push_toast(upd_tx, repaint_ctx, format!("Saved canvas to {saved}"), false);
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Canvas export failed: {err}"), true),
            }
        }
        BackendCommand::LoadBundle { path, session } => {
            let mut body = json!({ "file": path });
            if !session.is_empty() {
                body["session"] = json!(session);
            }
            match api_json::<Value>(http, "POST", &url.http_url("/api/bundles/load"), Some(body)).await {
                Ok(v) => {
                    if let Some(root) = v.get("root").and_then(Value::as_str) {
                        load_canvas_and_push(http, url, upd_tx, repaint_ctx, root, None).await;
                    }
                    push_toast(upd_tx, repaint_ctx, "Imported .acanvas bundle.".to_owned(), false);
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Bundle import failed: {err}"), true),
            }
        }
        BackendCommand::CreateNode { canvas_id, body } => {
            let path = format!("/api/canvases/{}/nodes", url_encode(&canvas_id));
            match api_json::<Node>(http, "POST", &url.http_url(&path), Some(body)).await {
                Ok(node) => push_update(
                    upd_tx,
                    repaint_ctx,
                    BackendUpdate::NodeCreated {
                        canvas_id,
                        node: Box::new(node),
                    },
                ),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Create node failed: {err}"), true),
            }
        }
        BackendCommand::PatchNode {
            node_id,
            patch,
            refresh_canvas: _,
        } => {
            let path = format!("/api/nodes/{}", url_encode(&node_id));
            if let Err(err) = api_json::<Value>(http, "PATCH", &url.http_url(&path), Some(patch)).await {
                push_toast(upd_tx, repaint_ctx, format!("Save failed: {err}"), true);
            }
        }
        BackendCommand::DeleteNode { node_id } => {
            let path = format!("/api/nodes/{}", url_encode(&node_id));
            if let Err(err) = api_json::<Value>(http, "DELETE", &url.http_url(&path), None).await {
                push_toast(upd_tx, repaint_ctx, format!("Delete failed: {err}"), true);
            }
        }
        BackendCommand::RestoreNode { node_id } => {
            let path = format!("/api/nodes/{}/restore", url_encode(&node_id));
            if let Err(err) = api_json::<Value>(http, "POST", &url.http_url(&path), None).await {
                push_toast(upd_tx, repaint_ctx, format!("Restore failed: {err}"), true);
            }
        }
        BackendCommand::MoveNodes { canvas_id, moves } => {
            let path = format!("/api/canvases/{}/positions", url_encode(&canvas_id));
            if let Err(err) = api_json::<Value>(
                http,
                "PATCH",
                &url.http_url(&path),
                Some(json!({ "moves": moves })),
            )
            .await
            {
                push_toast(upd_tx, repaint_ctx, format!("Move failed: {err}"), true);
            }
        }
        BackendCommand::MoveUml { canvas_id, moves } => {
            let path = format!("/api/canvases/{}/uml/positions", url_encode(&canvas_id));
            if let Err(err) = api_json::<Value>(
                http,
                "PATCH",
                &url.http_url(&path),
                Some(json!({ "moves": moves })),
            )
            .await
            {
                push_toast(upd_tx, repaint_ctx, format!("UML move failed: {err}"), true);
            }
        }
        BackendCommand::ConnectNodes {
            canvas_id,
            from,
            to,
        } => {
            let path = format!("/api/canvases/{}/edges", url_encode(&canvas_id));
            match api_json::<Edge>(
                http,
                "POST",
                &url.http_url(&path),
                Some(json!({ "from": from, "to": to })),
            )
            .await
            {
                Ok(edge) => push_update(
                    upd_tx,
                    repaint_ctx,
                    BackendUpdate::EdgeCreated { canvas_id, edge },
                ),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Connect failed: {err}"), true),
            }
        }
        BackendCommand::DeleteEdge { edge_id } => {
            let path = format!("/api/edges/{}", url_encode(&edge_id));
            if let Err(err) = api_json::<Value>(http, "DELETE", &url.http_url(&path), None).await {
                push_toast(upd_tx, repaint_ctx, format!("Disconnect failed: {err}"), true);
            }
        }
        BackendCommand::SetNodeState { node_id, state } => {
            let path = format!("/api/nodes/{}/state", url_encode(&node_id));
            if let Err(err) = api_json::<Value>(
                http,
                "PUT",
                &url.http_url(&path),
                Some(json!({ "state": state })),
            )
            .await
            {
                push_toast(upd_tx, repaint_ctx, format!("Save UI state failed: {err}"), true);
            }
        }
        BackendCommand::PatchShared {
            canvas_id,
            values,
            replace,
        } => {
            let path = format!("/api/canvases/{}/shared", url_encode(&canvas_id));
            if let Err(err) = api_json::<Value>(
                http,
                "PATCH",
                &url.http_url(&path),
                Some(json!({ "values": values, "replace": replace })),
            )
            .await
            {
                push_toast(upd_tx, repaint_ctx, format!("Shared state update failed: {err}"), true);
            }
        }
        BackendCommand::EmitUiEvent {
            node_id,
            event_type,
            payload,
        } => {
            let path = format!("/api/nodes/{}/events", url_encode(&node_id));
            if let Err(err) = api_json::<Value>(
                http,
                "POST",
                &url.http_url(&path),
                Some(json!({ "type": event_type, "payload": payload })),
            )
            .await
            {
                push_toast(upd_tx, repaint_ctx, format!("Emit event failed: {err}"), true);
            }
        }
        BackendCommand::CreateAnnotation {
            canvas_id,
            body,
            open_editor_after,
        } => {
            let path = format!("/api/canvases/{}/annotations", url_encode(&canvas_id));
            match api_json::<Annotation>(http, "POST", &url.http_url(&path), Some(body)).await {
                Ok(annotation) => push_update(
                    upd_tx,
                    repaint_ctx,
                    BackendUpdate::AnnotationCreated {
                        canvas_id,
                        annotation,
                        open_editor_after,
                    },
                ),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Could not add mark: {err}"), true),
            }
        }
        BackendCommand::PatchAnnotation { id, patch } => {
            let path = format!("/api/annotations/{}", url_encode(&id));
            match api_json::<Annotation>(http, "PATCH", &url.http_url(&path), Some(patch)).await {
                Ok(annotation) => push_update(
                    upd_tx,
                    repaint_ctx,
                    BackendUpdate::AnnotationUpdated(annotation),
                ),
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Could not save mark: {err}"), true),
            }
        }
        BackendCommand::DeleteAnnotation { id } => {
            let path = format!("/api/annotations/{}", url_encode(&id));
            if let Err(err) = api_json::<Value>(http, "DELETE", &url.http_url(&path), None).await {
                push_toast(upd_tx, repaint_ctx, format!("Could not delete mark: {err}"), true);
            }
        }
        BackendCommand::SendAnnotations { canvas_id, message } => {
            let path = format!("/api/canvases/{}/annotations/send", url_encode(&canvas_id));
            match api_json::<Value>(
                http,
                "POST",
                &url.http_url(&path),
                Some(json!({ "message": message })),
            )
            .await
            {
                Ok(v) => {
                    let sent_ids: Vec<String> = v
                        .get("sent")
                        .and_then(Value::as_array)
                        .map_or_default(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        });
                    let count = sent_ids.len();
                    push_update(
                        upd_tx,
                        repaint_ctx,
                        BackendUpdate::AnnotationsSent { sent_ids },
                    );
                    push_toast(
                        upd_tx,
                        repaint_ctx,
                        format!("Sent {count} mark{} to your agent.", if count == 1 { "" } else { "s" }),
                        false,
                    );
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Could not send marks: {err}"), true),
            }
        }
        BackendCommand::GenerateUmlCode { canvas_id, lang } => {
            let path = format!(
                "/api/canvases/{}/uml/code?lang={}",
                url_encode(&canvas_id),
                url_encode(&lang)
            );
            match api_json::<Value>(http, "GET", &url.http_url(&path), None).await {
                Ok(v) => {
                    let language = v
                        .get("language")
                        .and_then(Value::as_str)
                        .unwrap_or(&lang)
                        .to_owned();
                    let code = v
                        .get("code")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    push_update(upd_tx, repaint_ctx, BackendUpdate::UmlCode { language, code });
                }
                Err(err) => push_toast(upd_tx, repaint_ctx, format!("Code generation failed: {err}"), true),
            }
        }
        BackendCommand::FetchTexture { node_id, request_id } => {
            let full = url.http_url(&format!("/api/nodes/{}/texture.png", url_encode(&node_id)));
            let png_bytes = async {
                let response = http.get(full).timeout(Duration::from_secs(30)).send().await?;
                let response = response.error_for_status()?;
                let hash = response.headers().get(reqwest::header::ETAG)
                    .and_then(|value| value.to_str().ok())
                    .map(|value| value.trim_matches('"').to_owned());
                Ok::<_, reqwest::Error>((response.bytes().await?, hash))
            }
            .await;
            let (image, hash) = if let Ok((bytes, hash)) = png_bytes {
                let decode = move || {
                    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                        .ok()?
                        .into_rgba8();
                    let size = [image.width() as usize, image.height() as usize];
                    Some(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
                };
                #[cfg(not(target_arch = "wasm32"))]
                let image = tokio::task::spawn_blocking(decode).await.ok().flatten();
                #[cfg(target_arch = "wasm32")]
                let image = decode();
                (image, hash)
            } else {
                (None, None)
            };
            push_update(
                upd_tx,
                repaint_ctx,
                BackendUpdate::TextureLoaded { node_id, request_id, image, hash },
            );
        }
        BackendCommand::ReportView { canvas_id, node_id } => {
            let frame = json!({
                "kind": "view",
                "canvasId": canvas_id,
                "nodeId": node_id,
            });
            if ws_out_tx.send(frame.to_string()).is_err() {
                let path = format!("/api/canvases/{}/view", url_encode(&canvas_id));
                let _ = api_json::<Value>(
                    http,
                    "POST",
                    &url.http_url(&path),
                    Some(json!({ "nodeId": node_id })),
                )
                .await;
            }
        }
    }
}

async fn load_canvas_and_push(
    http: &reqwest::Client,
    url: &ServerUrl,
    upd_tx: &std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
    id: &str,
    focus_node: Option<String>,
) {
    let path = format!("/api/canvases/{}", url_encode(id));
    match api_json::<Canvas>(http, "GET", &url.http_url(&path), None).await {
        Ok(canvas) => push_update(
            upd_tx,
            repaint_ctx,
            BackendUpdate::CanvasLoaded {
                canvas: Box::new(canvas),
                focus_node,
            },
        ),
        Err(err) => push_toast(upd_tx, repaint_ctx, format!("Load canvas failed: {err}"), true),
    }
}

fn push_toast(
    upd_tx: &std_mpsc::Sender<BackendUpdate>,
    repaint_ctx: &Arc<Mutex<Option<egui::Context>>>,
    message: String,
    is_error: bool,
) {
    push_update(
        upd_tx,
        repaint_ctx,
        BackendUpdate::Toast { message, is_error },
    );
}

async fn api_json<T: DeserializeOwned>(
    http: &reqwest::Client,
    method: &str,
    full_url: &str,
    body: Option<Value>,
) -> Result<T, String> {
    let req = match method {
        "POST" => http.post(full_url),
        "PATCH" => http.patch(full_url),
        "PUT" => http.put(full_url),
        "DELETE" => http.delete(full_url),
        _ => http.get(full_url),
    };
    let req = match body {
        Some(v) => req.json(&v),
        None => req,
    };
    let resp = req
        .timeout(Duration::from_secs(if full_url.ends_with("/bundles/save") { 300 } else { 15 }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| status.to_string());
        return Err(msg);
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
async fn ensure_server(http: &reqwest::Client, config: &ClientConfig) -> Result<(), String> {
    if is_up(http, &config.server_url).await {
        return Ok(());
    }
    if !config.auto_start {
        return Err(format!(
            "canvas server not reachable at {}",
            config.server_url
        ));
    }

    let data_dir = config.root_dir.join("data");
    create_dir_all(&data_dir).map_err(|e| format!("could not create data dir: {e}"))?;
    let log_path = data_dir.join("server.log");
    let log_out = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("could not open {}: {e}", log_path.display()))?;
    let log_err = log_out
        .try_clone()
        .map_err(|e| format!("could not clone log file handle: {e}"))?;

    let bin = find_server_binary();
    let mut cmd = Command::new(&bin);
    cmd.current_dir(&config.root_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_out))
        .stderr(Stdio::from(log_err));

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not spawn {} ({e})", bin.display()))?;

    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "canvas server exited with {status} (see {})",
                log_path.display()
            ));
        }
        if is_up(http, &config.server_url).await {
            return Ok(());
        }
    }

    Err(format!(
        "could not start canvas server (see {})",
        log_path.display()
    ))
}

#[cfg(not(target_arch = "wasm32"))]
async fn is_up(http: &reqwest::Client, server_url: &ServerUrl) -> bool {
    http.get(server_url.http_url("/api/canvases"))
        .timeout(Duration::from_millis(800))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

#[cfg(not(target_arch = "wasm32"))]
fn find_server_binary() -> PathBuf {
    if let Ok(explicit) = std::env::var("CANVAS_SERVER_BIN")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(format!("canvas-server{}", std::env::consts::EXE_SUFFIX));
        if sibling.exists() {
            return sibling;
        }
    }
    Path::new("canvas-server").to_path_buf()
}
