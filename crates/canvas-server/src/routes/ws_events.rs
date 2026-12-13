//! `GET /api/ws` — bidirectional WebSocket stream for native egui viewers.

use axum::extract::State;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use canvas_core::ViewerFocus;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Request frame sent by connected WebSocket viewers.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum WsClientFrame {
    #[serde(rename_all = "camelCase")]
    View {
        canvas_id: String,
        node_id: Option<String>,
    },
    Ping,
}

/// Endpoint: `GET /api/ws`.
pub async fn endpoint(ws: WebSocketUpgrade, State(state): State<CanvasAppState>) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: CanvasAppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.events_tx.subscribe();

    if let Ok(hello) = serde_json::to_string(&ServerEvent::Hello {
        boot_id: state.boot_id.clone(),
    }) && sender.send(WsMessage::Text(hello.into())).await.is_err()
    {
        return;
    }

    let mut send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(text) = serde_json::to_string(&ev)
                        && sender.send(WsMessage::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let state_clone = state.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            let WsMessage::Text(text) = msg else {
                continue;
            };
            let Ok(frame) = serde_json::from_str::<WsClientFrame>(&text) else {
                continue;
            };
            if let WsClientFrame::View { canvas_id, node_id } = frame {
                let nid = node_id.filter(|s| !s.is_empty());
                state_clone.viewer_focus.write().await.insert(
                    canvas_id,
                    ViewerFocus {
                        focused_node_id: nid,
                        at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    },
                );
            }
        }
    });

    tokio::select! {
        _ = &mut send_task => recv_task.abort(),
        _ = &mut recv_task => send_task.abort(),
    }
}
