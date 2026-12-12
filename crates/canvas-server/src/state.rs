//! Shared server state, live broadcasting, and background snapshot scheduling.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use canvas_core::{CanvasStore, Error as CoreError, EventLog, Node, NodeKind, ViewerFocus};
use canvas_render::HeadlessRenderer;
use tokio::sync::{Mutex, RwLock, broadcast};
use uuid::Uuid;

use crate::events::ServerEvent;

/// Configuration for [`CanvasAppState`] and [`crate::build_router`].
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Directory holding `<id>.json` canvas files.
    pub data_dir: PathBuf,
    /// Path to `ui-events.json`.
    pub events_file: PathBuf,
    /// Directory holding `<sha256>.png` rendered board snapshots.
    pub cache_dir: PathBuf,
    /// Project root used to resolve relative folder/bundle paths.
    pub root_dir: PathBuf,
    /// Base URL reported in screenshot responses (`http://127.0.0.1:<port>`).
    pub base_url: String,
}

/// Shared application state for the HTTP/SSE/WS router.
#[derive(Debug, Clone)]
pub struct CanvasAppState {
    /// File-backed canvas store.
    pub store: Arc<RwLock<CanvasStore>>,
    /// Ring-buffered UI event log.
    pub event_log: Arc<Mutex<EventLog>>,
    /// Per-canvas viewer focus reported by the UI.
    pub viewer_focus: Arc<RwLock<HashMap<String, ViewerFocus>>>,
    /// Broadcast channel for live SSE & WebSocket subscribers.
    pub events_tx: broadcast::Sender<ServerEvent>,
    /// Warm headless Chromium renderer & content-hash PNG cache.
    pub renderer: Arc<HeadlessRenderer>,
    /// Random boot identifier for SSE/WS `hello` messages.
    pub boot_id: String,
    /// Project root for resolving relative paths.
    pub root_dir: PathBuf,
    /// Base URL of this server.
    pub base_url: String,
}

impl CanvasAppState {
    /// Initialize the store, event log, and renderer from `config`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] if the store directory cannot be created or read.
    pub fn open(config: ServerConfig) -> canvas_core::Result<Self> {
        let store = CanvasStore::open(&config.data_dir)?;
        let event_log = EventLog::open(&config.events_file);
        let (events_tx, _) = broadcast::channel(512);
        let boot_id = Uuid::new_v4().simple().to_string()[..8].to_owned();
        let renderer = Arc::new(HeadlessRenderer::new(&config.cache_dir));

        Ok(Self {
            store: Arc::new(RwLock::new(store)),
            event_log: Arc::new(Mutex::new(event_log)),
            viewer_focus: Arc::new(RwLock::new(HashMap::new())),
            events_tx,
            renderer,
            boot_id,
            root_dir: config.root_dir,
            base_url: config.base_url,
        })
    }

    /// Broadcast a live event to all SSE and WebSocket clients.
    pub fn broadcast(&self, event: ServerEvent) {
        let _ = self.events_tx.send(event);
    }

    /// Enqueue an asynchronous 2× DPR PNG snapshot render for an `Html` or `Diagram` node.
    pub fn schedule_node_render(&self, canvas_id: String, node: Node) {
        if !matches!(node.kind, NodeKind::Html | NodeKind::Diagram) {
            return;
        }
        if let Some(hash) = HeadlessRenderer::node_hash(&node, 2)
            && self.renderer.cache().path_for(&hash).is_file()
        {
            self.broadcast(ServerEvent::NodeTextureUpdated {
                canvas_id,
                node_id: node.id,
                hash: hash.into_inner(),
                rev: node.rev,
            });
            return;
        }
        let renderer = Arc::clone(&self.renderer);
        let events_tx = self.events_tx.clone();
        let node_id = node.id.clone();
        let rev = node.rev;
        tokio::spawn(async move {
            match renderer.render_node_snapshot(&node, 2).await {
                Ok(out) => {
                    let _ = events_tx.send(ServerEvent::NodeTextureUpdated {
                        canvas_id,
                        node_id,
                        hash: out.hash.into_inner(),
                        rev,
                    });
                }
                Err(error) => {
                    tracing::debug!(%node_id, %error, "background snapshot render failed");
                }
            }
        });
    }

    /// Look up the session owning `canvas_id` if any.
    pub async fn session_of_canvas(&self, canvas_id: &str) -> Option<String> {
        let guard = self.store.read().await;
        guard
            .peek_canvas(canvas_id)
            .and_then(|c| c.session.clone())
    }

    /// Emit a [`ServerEvent::Canvas`] tagged with the canvas's session.
    pub async fn emit_canvas_event(
        &self,
        canvas_id: &str,
        action: &str,
        node_id: Option<String>,
        title: Option<String>,
    ) {
        let session = self.session_of_canvas(canvas_id).await;
        self.broadcast(ServerEvent::Canvas {
            canvas_id: canvas_id.to_owned(),
            action: action.to_owned(),
            node_id,
            title,
            session,
        });
    }
}

/// Ensure `CoreError` remains reachable for callers.
pub type StateResult<T> = std::result::Result<T, CoreError>;
