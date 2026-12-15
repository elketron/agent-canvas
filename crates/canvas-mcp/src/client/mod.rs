//! HTTP client and session management for `canvas-mcp`.

mod server_proc;
mod sse;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::{Mutex, RwLock, mpsc};

use crate::tools::url_encode;

const SESSION_KEYS: [&str; 3] = [
    "ai.opencode/sessionID",
    "composer/session",
    "opencode/session",
];

/// Configuration for [`McpClient`] (no `impl` block).
#[derive(Debug, Clone)]
pub struct McpConfig {
    /// Target `canvas-server` base URL.
    pub base_url: String,
    /// True if `CANVAS_URL` was explicitly set (disables auto-spawning `canvas-server`).
    pub explicit_url: bool,
    /// Working directory / project root for `data/server.log`.
    pub root_dir: PathBuf,
    /// Optional `OPENCODE_SESSION_ID` fallback.
    pub env_session: Option<String>,
}

/// Client talking to `canvas-server` on behalf of an MCP stdio session.
#[derive(Debug, Clone)]
pub struct McpClient {
    pub(crate) base_url: String,
    pub(crate) explicit_url: bool,
    pub(crate) root_dir: PathBuf,
    pub(crate) http: reqwest::Client,
    pub(crate) server_lock: Arc<Mutex<bool>>,
    pub(crate) env_session: Option<String>,
    pub(crate) last_session: Arc<RwLock<Option<String>>>,
    pub(crate) canvas_sessions: Arc<RwLock<HashMap<String, String>>>,
    pub(crate) out_tx: mpsc::UnboundedSender<Value>,
}

impl McpClient {
    /// Create a new MCP client writing JSON-RPC responses/notifications to `out_tx`.
    #[must_use]
    pub fn new(config: McpConfig, out_tx: mpsc::UnboundedSender<Value>) -> Self {
        Self {
            base_url: config.base_url.trim_end_matches('/').to_owned(),
            explicit_url: config.explicit_url,
            root_dir: config.root_dir,
            http: reqwest::Client::new(),
            server_lock: Arc::new(Mutex::new(false)),
            env_session: config.env_session,
            last_session: Arc::new(RwLock::new(None)),
            canvas_sessions: Arc::new(RwLock::new(HashMap::new())),
            out_tx,
        }
    }

    /// Server base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Build the user-facing view URL for a canvas, optional node, and optional session.
    #[must_use]
    pub fn view_url(&self, canvas: Option<&str>, node: Option<&str>, session: Option<&str>) -> String {
        let mut qs = String::new();
        if let Some(s) = session {
            let _ = write!(qs, "session={}&", url_encode(s));
        }
        if let Some(c) = canvas {
            let _ = write!(qs, "canvas={}", url_encode(c));
        }
        let hash = node.map_or_else(String::new, |n| format!("#node={n}"));
        format!("{}/?{qs}{hash}", self.base_url)
    }

    /// Perform an HTTP API call against `canvas-server`, auto-restarting once on connection error.
    ///
    /// # Errors
    ///
    /// Returns the server's error message or HTTP status description.
    pub async fn api(
        &self,
        method: &str,
        path: &str,
        payload: Option<Value>,
    ) -> Result<Value, String> {
        self.ensure_server().await?;
        let res = if let Ok(r) = self.send_http(method, path, payload.as_ref()).await {
            r
        } else {
            self.server_gone().await;
            self.ensure_server().await?;
            self.send_http(method, path, payload.as_ref())
                .await
                .map_err(|e| e.to_string())?
        };

        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            let msg = parsed
                .get("error")
                .and_then(Value::as_str)
                .map_or_else(|| status.to_string(), str::to_owned);
            return Err(msg);
        }
        Ok(parsed)
    }

    async fn send_http(
        &self,
        method: &str,
        path: &str,
        payload: Option<&Value>,
    ) -> reqwest::Result<reqwest::Response> {
        let url = format!("{}{}", self.base_url, path);
        let req = match method {
            "POST" => self.http.post(url),
            "PATCH" => self.http.patch(url),
            "PUT" => self.http.put(url),
            "DELETE" => self.http.delete(url),
            _ => self.http.get(url),
        };
        let req = match payload {
            Some(body) => req.json(body),
            None => req,
        };
        req.send().await
    }

    /// Resolve which canvas id a tool call operates on: explicit `canvas`, else the session's
    /// `"main"` canvas, else `"main"`.
    ///
    /// # Errors
    ///
    /// Returns an error if the server lookup fails.
    pub async fn resolve_canvas(
        &self,
        args: &Value,
        session: Option<&str>,
    ) -> Result<String, String> {
        if let Some(explicit) = args
            .get("canvas")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Ok(explicit.to_owned());
        }
        let Some(sess) = session else {
            return Ok("main".to_owned());
        };
        match self
            .api(
                "GET",
                &format!("/api/canvases/default?session={}", url_encode(sess)),
                None,
            )
            .await
        {
            Ok(c) => Ok(c
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("main")
                .to_owned()),
            Err(err) if err.to_ascii_lowercase().contains("not found") => Ok("main".to_owned()),
            Err(err) => Err(err),
        }
    }

    /// Resolve the session workspace for a `tools/call` request and record caller ownership.
    pub async fn resolve_session(&self, params: &Value) -> (Value, Option<String>) {
        let host = params.get("_meta").and_then(|meta| {
            SESSION_KEYS.iter().find_map(|key| {
                meta.get(*key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
        });

        let mut caller_session = self.env_session.clone();
        if let Some(h) = host {
            *self.last_session.write().await = Some(h.clone());
            caller_session = Some(h);
        }

        let args = params
            .get("arguments")
            .filter(|a| a.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));

        let explicit = args
            .get("session")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        if let Some(caller) = &caller_session {
            let mut map = self.canvas_sessions.write().await;
            for key in ["canvas_id", "canvas", "canvasId"] {
                if let Some(cid) = args.get(key).and_then(Value::as_str) {
                    map.insert(cid.to_owned(), caller.clone());
                }
            }
        }

        (args, explicit.or(caller_session))
    }

    pub(crate) fn send(&self, payload: Value) {
        let _ = self.out_tx.send(payload);
    }
}
