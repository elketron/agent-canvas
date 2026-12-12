//! SSE event follower forwarding UI events and annotation batches to the MCP host.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};

use super::McpClient;
use crate::tools::url_encode;

impl McpClient {
    /// Spawn the background SSE event follower that forwards UI events and annotation batches.
    #[must_use]
    pub fn spawn_event_follower(&self) -> tokio::task::JoinHandle<()> {
        let client = self.clone();
        tokio::spawn(async move {
            loop {
                if let Err(err) = client.follow_once().await {
                    tracing::debug!(%err, "event stream disconnected");
                }
                client.server_gone().await;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        })
    }

    async fn follow_once(&self) -> Result<(), String> {
        self.ensure_server().await?;
        let resp = self
            .http
            .get(format!("{}/api/events", self.base_url))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("events: {}", resp.status()));
        }

        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| e.to_string())?;
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(cut) = buf.find("\n\n") {
                let frame = buf[..cut].to_owned();
                buf.drain(..cut + 2);
                let data: String = frame
                    .lines()
                    .filter_map(|l| l.strip_prefix("data: "))
                    .collect::<Vec<_>>()
                    .join("\n");
                if data.is_empty() {
                    continue;
                }
                let Ok(ev) = serde_json::from_str::<Value>(&data) else {
                    continue;
                };
                let kind = ev.get("kind").and_then(Value::as_str).unwrap_or("");
                if kind == "ui-event" {
                    let c = self.clone();
                    tokio::spawn(async move { c.forward_ui_event(&ev).await });
                } else if kind == "annotations" {
                    let c = self.clone();
                    tokio::spawn(async move { c.forward_annotations(&ev).await });
                }
            }
        }
        Ok(())
    }

    async fn forward_ui_event(&self, ev: &Value) {
        let canvas_id = ev.get("canvasId").and_then(Value::as_str).unwrap_or("");
        let node_id = ev.get("nodeId").and_then(Value::as_str).unwrap_or("");
        let session = ev
            .get("session")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                self.canvas_sessions
                    .try_read()
                    .ok()
                    .and_then(|m| m.get(canvas_id).cloned())
            });
        if session.is_none() && self.last_session.read().await.is_none() {
            return;
        }
        let title = self
            .api("GET", &format!("/api/nodes/{}", url_encode(node_id)), None)
            .await
            .ok()
            .and_then(|n| n.get("title").and_then(Value::as_str).map(str::to_owned));

        let ev_type = ev
            .pointer("/event/type")
            .and_then(Value::as_str)
            .unwrap_or("event");
        let label = title.map_or_else(|| format!("node {node_id}"), |t| format!("\"{t}\""));
        let mut params = json!({
            "text": format!("the user did \"{ev_type}\" in {label} (canvas {canvas_id}, node {node_id})"),
            "data": {
                "canvasId": canvas_id,
                "nodeId": node_id,
                "session": session,
                "type": ev_type,
                "payload": ev.pointer("/event/payload").cloned().unwrap_or(Value::Null),
                "at": ev.pointer("/event/at").cloned().unwrap_or(Value::Null),
            }
        });
        if let Some(s) = &session
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert("session".to_owned(), Value::String(s.clone()));
        }
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/composer/event",
            "params": params,
        }));
    }

    #[allow(clippy::too_many_lines)]
    async fn forward_annotations(&self, ev: &Value) {
        let canvas_id = ev.get("canvasId").and_then(Value::as_str).unwrap_or("");
        let session = ev
            .get("session")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                self.canvas_sessions
                    .try_read()
                    .ok()
                    .and_then(|m| m.get(canvas_id).cloned())
            });
        if session.is_none() && self.last_session.read().await.is_none() {
            return;
        }
        let canvas = self
            .api(
                "GET",
                &format!("/api/canvases/{}", url_encode(canvas_id)),
                None,
            )
            .await
            .ok();
        let ids: HashSet<String> = ev
            .pointer("/batch/annotationIds")
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            });
        let titles: HashMap<String, String> = canvas
            .as_ref()
            .and_then(|c| c.get("nodes"))
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter_map(|n| {
                        Some((
                            n.get("id")?.as_str()?.to_owned(),
                            n.get("title")?.as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            });
        let marks: Vec<&Value> = canvas
            .as_ref()
            .and_then(|c| c.get("annotations"))
            .and_then(Value::as_array)
            .map_or_default(|arr| {
                arr.iter()
                    .filter(|a| {
                        a.get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| ids.contains(id))
                    })
                    .collect()
            });
        let summary: String = marks
            .iter()
            .map(|a| {
                let on = a
                    .get("nodeId")
                    .and_then(Value::as_str)
                    .and_then(|nid| titles.get(nid))
                    .map_or_else(String::new, |t| format!(" on \"{t}\""));
                let kind = a.get("kind").and_then(Value::as_str).unwrap_or("pin");
                if kind == "pin" || kind == "text" {
                    format!(
                        "{kind} {}{on}",
                        serde_json::to_string(&a["text"]).unwrap_or_default()
                    )
                } else {
                    format!("a {kind}{on}")
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        let canvas_name = canvas
            .as_ref()
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(canvas_id);
        let msg = ev
            .pointer("/batch/message")
            .and_then(Value::as_str)
            .unwrap_or("");
        let msg_note = if msg.is_empty() {
            String::new()
        } else {
            format!(" — note: {msg}")
        };
        let mut params = json!({
            "text": format!(
                "the user sent {} annotation(s) on canvas \"{canvas_name}\": {summary}{msg_note}. \
                 Read them with get_annotations (include_image: true for a picture of the marked area) \
                 and mark them done with resolve_annotations.",
                marks.len()
            ),
            "data": {
                "canvasId": canvas_id,
                "session": session,
                "batchId": ev.pointer("/batch/id").cloned().unwrap_or(Value::Null),
                "annotationIds": ev.pointer("/batch/annotationIds").cloned().unwrap_or_else(|| json!([])),
                "message": msg,
            }
        });
        if let Some(s) = &session
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert("session".to_owned(), Value::String(s.clone()));
        }
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/composer/event",
            "params": params,
        }));
    }
}
