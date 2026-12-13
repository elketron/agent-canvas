//! Minimal Chrome `DevTools` Protocol client over WebSocket (`tokio-tungstenite`).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

use crate::{Error, Result};

type PendingMap = HashMap<u64, oneshot::Sender<Result<Value>>>;

/// Connected CDP WebSocket client supporting multiplexed browser & page session commands.
#[derive(Debug, Clone)]
pub struct CdpClient {
    tx: mpsc::UnboundedSender<String>,
    pending: Arc<Mutex<PendingMap>>,
    next_id: Arc<AtomicU64>,
    alive: Arc<std::sync::atomic::AtomicBool>,
}

impl CdpClient {
    /// Connect to a CDP browser or page WebSocket endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Cdp`] if the WebSocket handshake fails or times out.
    pub async fn connect(ws_url: &str, timeout: Duration) -> Result<Self> {
        let connect_res = tokio::time::timeout(timeout, tokio_tungstenite::connect_async(ws_url))
            .await
            .map_err(|_| Error::Cdp(format!("CDP connect timed out: {ws_url}")))?
            .map_err(|e| Error::Cdp(format!("CDP connect failed ({ws_url}): {e}")))?;

        let (ws_stream, _) = connect_res;
        let (mut write, mut read) = ws_stream.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let pending: Arc<Mutex<PendingMap>> = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));

        let writer_alive = Arc::clone(&alive);
        tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if write.send(Message::Text(msg.into())).await.is_err() {
                    break;
                }
            }
            writer_alive.store(false, Ordering::Relaxed);
        });

        let reader_pending = Arc::clone(&pending);
        let reader_alive = Arc::clone(&alive);
        tokio::spawn(async move {
            while let Some(Ok(frame)) = read.next().await {
                let text = match frame {
                    Message::Text(t) => t.to_string(),
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(val) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if let Some(id) = val.get("id").and_then(Value::as_u64)
                    && let Some(waiter) = reader_pending.lock().await.remove(&id)
                {
                    if let Some(err) = val.get("error") {
                        let msg = err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown CDP error");
                        let _ = waiter.send(Err(Error::Cdp(msg.to_owned())));
                    } else {
                        let result = val.get("result").cloned().unwrap_or(Value::Null);
                        let _ = waiter.send(Ok(result));
                    }
                }
            }
            reader_alive.store(false, Ordering::Relaxed);
            let mut map = reader_pending.lock().await;
            for (_, waiter) in map.drain() {
                let _ = waiter.send(Err(Error::Cdp("CDP connection closed".to_owned())));
            }
        });

        Ok(Self {
            tx,
            pending,
            next_id: Arc::new(AtomicU64::new(1)),
            alive,
        })
    }

    /// Whether the underlying WebSocket is still open.
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Send a CDP command (optionally scoped to a flat `session_id`) and await its result.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Cdp`] on transport failure, timeout, or protocol error.
    pub async fn call(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        if !self.is_alive() {
            return Err(Error::Cdp("CDP connection is closed".to_owned()));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (wait_tx, wait_rx) = oneshot::channel();
        self.pending.lock().await.insert(id, wait_tx);

        let mut payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let Some(sid) = session_id
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("sessionId".to_owned(), Value::String(sid.to_owned()));
        }

        let encoded = serde_json::to_string(&payload)
            .map_err(|e| Error::Cdp(format!("CDP serialize failed: {e}")))?;
        if self.tx.send(encoded).is_err() {
            self.pending.lock().await.remove(&id);
            return Err(Error::Cdp("CDP writer channel closed".to_owned()));
        }

        match tokio::time::timeout(timeout, wait_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(Error::Cdp("CDP response channel dropped".to_owned())),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(Error::Cdp(format!("CDP call timed out: {method}")))
            }
        }
    }
}
