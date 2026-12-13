//! Warm headless Chromium renderer for 2× DPR board snapshots and screenshots.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use canvas_core::{MERMAID_THEME, Node, NodeKind};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Semaphore, broadcast};

use crate::browser::{WarmBrowser, attach_target, close_target, create_target};
use crate::cache::RenderCache;
use crate::canvas_doc::build_canvas_document;
use crate::cdp::CdpClient;
use crate::error::{Error, Result};
use crate::snapshot_hash::SnapshotHash;
use crate::types::{CaptureOptions, CaptureResult, SnapshotOutput};

const MERMAID_ESM: &str = "https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.esm.min.mjs";

type InflightMap =
    HashMap<SnapshotHash, broadcast::Sender<std::result::Result<Vec<u8>, String>>>;

/// Manages one warm headless Chromium process and content-hash PNG cache.
#[derive(Debug, Clone)]
pub struct HeadlessRenderer {
    cache: RenderCache,
    browser: Arc<Mutex<Option<WarmBrowser>>>,
    inflight: Arc<Mutex<InflightMap>>,
    render_slots: Arc<Semaphore>,
}

impl HeadlessRenderer {
    /// Create a renderer storing PNG snapshots under `cache_dir`.
    #[must_use]
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            cache: RenderCache::new(cache_dir),
            browser: Arc::new(Mutex::new(None)),
            inflight: Arc::new(Mutex::new(HashMap::new())),
            render_slots: Arc::new(Semaphore::new(4)),
        }
    }

    /// Access the underlying disk cache.
    #[must_use]
    pub fn cache(&self) -> &RenderCache {
        &self.cache
    }

    /// Compute the snapshot cache key for a node at `dpr`× scale.
    #[must_use]
    pub fn node_hash(node: &Node, dpr: u32) -> Option<SnapshotHash> {
        if !matches!(node.kind, NodeKind::Html | NodeKind::Diagram) {
            return None;
        }
        let (width, height) = clamp_node_viewport(node);
        let dpr = dpr.clamp(1, 4);
        Some(SnapshotHash::compute(
            node.kind,
            &node.content,
            width,
            height,
            dpr,
        ))
    }

    /// Return a cached PNG snapshot if already on disk, without launching Chromium.
    #[must_use]
    pub fn get_cached_node_snapshot(&self, node: &Node, dpr: u32) -> Option<SnapshotOutput> {
        let hash = Self::node_hash(node, dpr)?;
        let png = self.cache.get(&hash)?;
        Some(SnapshotOutput {
            hash,
            png,
            cached: true,
        })
    }

    /// Render (or fetch from disk cache) a 2× DPR PNG snapshot of an HTML or Mermaid node.
    /// Concurrent callers requesting the same content hash share one Chromium render.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedNodeKind`] for non-HTML/diagram nodes, or launch/CDP errors.
    pub async fn render_node_snapshot(&self, node: &Node, dpr: u32) -> Result<SnapshotOutput> {
        if !matches!(node.kind, NodeKind::Html | NodeKind::Diagram) {
            return Err(Error::UnsupportedNodeKind);
        }
        let (width, height) = clamp_node_viewport(node);
        let dpr = dpr.clamp(1, 4);
        let hash = SnapshotHash::compute(node.kind, &node.content, width, height, dpr);

        if let Some(png) = self.cache.get(&hash) {
            return Ok(SnapshotOutput {
                hash,
                png,
                cached: true,
            });
        }

        let mut inflight = self.inflight.lock().await;
        if let Some(tx) = inflight.get(&hash) {
            let mut rx = tx.subscribe();
            drop(inflight);
            return match rx.recv().await {
                Ok(Ok(png)) => Ok(SnapshotOutput { hash, png, cached: true }),
                Ok(Err(msg)) => Err(Error::Cdp(msg)),
                Err(_) => Err(Error::Cdp("render waiter dropped".to_owned())),
            };
        }
        // The previous renderer may have published the cache entry before we took the lock.
        if let Some(png) = self.cache.get(&hash) {
            return Ok(SnapshotOutput { hash, png, cached: true });
        }
        let (tx, _) = broadcast::channel(1);
        inflight.insert(hash.clone(), tx.clone());
        drop(inflight);

        // A dropped HTTP request must not cancel work shared by other callers.
        let renderer = self.clone();
        let node = node.clone();
        tokio::spawn(async move {
            let result = renderer.render_node_uncached(&node, width, height, dpr).await;
            if let Ok(png) = &result
                && let Err(err) = renderer.cache.put(&hash, png)
            {
                tracing::warn!(hash = %hash.as_str(), %err, "failed to write render cache");
            }
            let mut inflight = renderer.inflight.lock().await;
            inflight.remove(&hash);
            let _ = tx.send(result.as_ref().map(Clone::clone).map_err(ToString::to_string));
            result.map(|png| SnapshotOutput { hash, png, cached: false })
        })
        .await
        .map_err(|err| Error::Cdp(err.to_string()))?
    }

    async fn render_node_uncached(
        &self,
        node: &Node,
        width: u32,
        height: u32,
        dpr: u32,
    ) -> Result<Vec<u8>> {
        let _slot = self.render_slots.acquire().await.map_err(|err| Error::Cdp(err.to_string()))?;
        let html = match node.kind {
            NodeKind::Html => node.content.clone(),
            NodeKind::Diagram => mermaid_document(node),
            _ => return Err(Error::UnsupportedNodeKind),
        };

        let cdp = self.ensure_browser().await?;
        let target_id = create_target(&cdp, "about:blank").await?;
        let result = render_html_in_target(
            &cdp,
            &target_id,
            &html,
            width,
            height,
            f64::from(dpr),
            node.kind == NodeKind::Diagram,
        )
        .await;
        let _ = close_target(&cdp, &target_id).await;
        result
    }

    /// Capture a screenshot for the MCP `screenshot` or `get_annotations(include_image: true)` tools.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Launch`] or [`Error::Cdp`] if browser capture fails.
    pub async fn capture_screenshot(&self, opts: CaptureOptions) -> Result<CaptureResult> {
        let width = opts.width.unwrap_or(1440).clamp(320, 3840);
        let height = opts.height.unwrap_or(900).clamp(240, 2160);
        let canvas_id = opts
            .canvas_id
            .clone()
            .or_else(|| opts.canvas.as_ref().map(|c| c.id.clone()))
            .unwrap_or_else(|| "main".to_owned());

        if opts.box_rect.is_none()
            && let Some(node) = &opts.direct_node
            && matches!(node.kind, NodeKind::Html | NodeKind::Diagram)
        {
            let snap = self.render_node_snapshot(node, 2).await?;
            let (nw, nh) = clamp_node_viewport(node);
            return Ok(CaptureResult {
                png: snap.png,
                source: "headless".to_owned(),
                cdp_url: None,
                canvas_id,
                node_id: Some(node.id.clone()),
                url: format!(
                    "{}/api/nodes/{}/render",
                    opts.base_url.trim_end_matches('/'),
                    node.id
                ),
                viewport: (nw, nh),
            });
        }

        let Some(canvas) = opts.canvas.as_ref() else {
            return Err(Error::Cdp(format!(
                "canvas \"{canvas_id}\" data is required for headless screenshot capture"
            )));
        };

        // Pre-render embedded HTML/Diagram nodes (hitting disk cache when available)
        // so the self-contained compositor embeds crisp rasterized board previews.
        let mut snapshots = HashMap::new();
        for node in &canvas.nodes {
            if !matches!(node.kind, NodeKind::Html | NodeKind::Diagram) {
                continue;
            }
            if let Some(target_nid) = opts.node_id.as_deref()
                && node.id != target_nid
            {
                continue;
            }
            if let Ok(snap) = self.render_node_snapshot(node, 2).await {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&snap.png);
                snapshots.insert(node.id.clone(), b64);
            }
        }

        let html = build_canvas_document(
            canvas,
            &snapshots,
            (width, height),
            opts.node_id.as_deref(),
            opts.box_rect,
        );
        let _slot = self
            .render_slots
            .acquire()
            .await
            .map_err(|err| Error::Cdp(err.to_string()))?;
        let cdp = self.ensure_browser().await?;
        let target_id = create_target(&cdp, "about:blank").await?;
        let png = render_html_in_target(&cdp, &target_id, &html, width, height, 1.0, false).await;
        let _ = close_target(&cdp, &target_id).await;
        let png = png?;

        let url = format!(
            "{}/api/canvases/{}",
            opts.base_url.trim_end_matches('/'),
            canvas_id
        );
        Ok(CaptureResult {
            png,
            source: "headless".to_owned(),
            cdp_url: None,
            canvas_id,
            node_id: opts.node_id,
            url,
            viewport: (width, height),
        })
    }

    async fn ensure_browser(&self) -> Result<CdpClient> {
        let mut guard = self.browser.lock().await;
        if let Some(existing) = guard.as_mut()
            && existing.is_alive()
        {
            return Ok(existing.cdp());
        }
        if let Some(mut stale) = guard.take() {
            stale.kill().await;
        }

        let launched = WarmBrowser::launch().await?;
        let cdp = launched.cdp();
        *guard = Some(launched);
        Ok(cdp)
    }

    /// Terminate the warm headless browser if running.
    pub async fn shutdown(&self) {
        if let Some(mut b) = self.browser.lock().await.take() {
            b.kill().await;
        }
    }
}

async fn render_html_in_target(
    cdp: &CdpClient,
    target_id: &str,
    html: &str,
    width: u32,
    height: u32,
    dpr: f64,
    wait_mermaid: bool,
) -> Result<Vec<u8>> {
    let sid = attach_target(cdp, target_id).await?;
    let timeout = Duration::from_secs(15);

    cdp.call(Some(&sid), "Page.enable", json!({}), timeout)
        .await?;
    cdp.call(Some(&sid), "Runtime.enable", json!({}), timeout)
        .await?;
    cdp.call(
        Some(&sid),
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": width,
            "height": height,
            "deviceScaleFactor": dpr,
            "mobile": false,
        }),
        timeout,
    )
    .await?;
    cdp.call(
        Some(&sid),
        "Emulation.setDefaultBackgroundColorOverride",
        json!({ "color": { "r": 14, "g": 14, "b": 15, "a": 1.0 } }),
        timeout,
    )
    .await?;

    let frame_tree = cdp
        .call(Some(&sid), "Page.getFrameTree", json!({}), timeout)
        .await?;
    let frame_id = frame_tree
        .pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Cdp("missing root frameId".to_owned()))?;

    cdp.call(
        Some(&sid),
        "Page.setDocumentContent",
        json!({ "frameId": frame_id, "html": html }),
        timeout,
    )
    .await?;

    let settle_script = if wait_mermaid {
        r"(async () => {
            const start = Date.now();
            while (!window.__mermaidDone && Date.now() - start < 8000) {
                await new Promise(r => setTimeout(r, 40));
            }
            try { await document.fonts?.ready; } catch {}
            await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
            return true;
        })()"
    } else {
        r"(async () => {
            try { await document.fonts?.ready; } catch {}
            await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
            return true;
        })()"
    };

    let _ = cdp
        .call(
            Some(&sid),
            "Runtime.evaluate",
            json!({
                "expression": settle_script,
                "awaitPromise": true,
            }),
            Duration::from_secs(12),
        )
        .await;

    let shot = cdp
        .call(
            Some(&sid),
            "Page.captureScreenshot",
            json!({ "format": "png", "fromSurface": true }),
            timeout,
        )
        .await?;
    let b64 = shot
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Cdp("Page.captureScreenshot returned no data".to_owned()))?;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| Error::Cdp(format!("invalid screenshot base64: {e}")))
}

fn clamp_node_viewport(node: &Node) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let w = node.w.round().clamp(80.0, 3840.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let h = node.h.round().clamp(80.0, 2160.0) as u32;
    (w, h)
}

fn mermaid_document(node: &Node) -> String {
    let title = esc_html(&node.title);
    let source = esc_html(&node.content);
    let theme_json = MERMAID_THEME;
    format!(
        r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
  html, body {{
    height: 100%;
    margin: 0;
    overflow: hidden;
    background: #171718;
    font-family: "JetBrains Mono", ui-monospace, monospace;
  }}
  body {{ box-sizing: border-box; padding: 16px; }}
  .mermaid {{ width: 100%; height: 100%; margin: 0; }}
  .mermaid svg {{
    display: block;
    width: 100%;
    height: 100%;
    max-width: none !important;
  }}
  .err {{
    color: #e05a5a;
    background: #2b1515;
    border: 1px solid #e05a5a;
    padding: 12px 16px;
    font-size: 13px;
    white-space: pre-wrap;
  }}
</style>
</head>
<body>
<pre class="mermaid">{source}</pre>
<script type="module">
  window.__mermaidDone = false;
  try {{
    const m = (await import("{MERMAID_ESM}")).default;
    const theme = {theme_json};
    m.initialize({{
      startOnLoad: false,
      theme: "base",
      securityLevel: "strict",
      fontFamily: theme.fontFamily,
      themeVariables: theme,
    }});
    await m.run({{ querySelector: ".mermaid" }});
    const svg = document.querySelector(".mermaid svg");
    svg?.removeAttribute("width");
    svg?.removeAttribute("height");
  }} catch (err) {{
    const el = document.createElement("pre");
    el.className = "err";
    el.textContent = String(err);
    document.body.replaceChildren(el);
  }} finally {{
    window.__mermaidDone = true;
  }}
</script>
</body>
</html>"#
    )
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use canvas_core::{Author, Node, NodeKind};

    use super::HeadlessRenderer;
    use crate::browser::WarmBrowser;

    #[tokio::test]
    async fn renders_html_at_2x_dpr_and_hits_disk_cache() {
        if WarmBrowser::find_executable().is_none() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let renderer = HeadlessRenderer::new(tmp.path());
        let node = Node {
            id: "n1".to_owned(),
            kind: NodeKind::Html,
            title: "Card".to_owned(),
            content: "<!doctype html><html><body style='margin:0;background:#0e0e0f;color:#c2c0b6'><h1>Hello</h1></body></html>".to_owned(),
            subtitle: None,
            group: None,
            color: None,
            meta: None,
            parent_id: None,
            collapsed: None,
            sub_canvas_id: None,
            state: None,
            x: 0.0,
            y: 0.0,
            w: 320.0,
            h: 200.0,
            author: Author::Agent,
            rev: 1,
            created_at: String::new(),
            updated_at: String::new(),
            history: Vec::new(),
            extra: HashMap::new().into_iter().collect(),
        };

        let mut other = node.clone();
        other.w = 400.0;
        let (first, shared, distinct) = tokio::join!(
            renderer.render_node_snapshot(&node, 2),
            renderer.render_node_snapshot(&node, 2),
            renderer.render_node_snapshot(&other, 2),
        );
        let first = first.unwrap();
        let shared = shared.unwrap();
        let distinct = distinct.unwrap();
        assert_ne!(first.cached, shared.cached);
        assert_eq!(first.hash, shared.hash);
        assert_eq!(first.png, shared.png);
        assert_ne!(first.hash, distinct.hash);
        assert_eq!(
            u32::from_be_bytes(distinct.png[16..20].try_into().unwrap()),
            800,
        );
        assert_eq!(&first.png[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes(first.png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(first.png[20..24].try_into().unwrap());
        assert_eq!((w, h), (640, 400));

        let second = renderer.render_node_snapshot(&node, 2).await.unwrap();
        assert!(second.cached);
        assert_eq!(first.hash, second.hash);
        assert_eq!(first.png, second.png);

        renderer.shutdown().await;
    }

    #[tokio::test]
    async fn captures_full_canvas_without_web_frontend() {
        if WarmBrowser::find_executable().is_none() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut store = canvas_core::CanvasStore::open(tmp.path().join("canvases")).unwrap();
        let canvas = store
            .create_canvas("Shot Test", canvas_core::CanvasMode::Board, None, None)
            .unwrap();
        store
            .add_node(
                &canvas.id,
                canvas_core::AddNodeInput {
                    kind: Some(NodeKind::Note),
                    title: Some("Note".to_owned()),
                    content: Some("Rendered purely in Rust".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        let loaded = store.get_canvas(&canvas.id).unwrap().clone();

        let renderer = HeadlessRenderer::new(tmp.path().join("cache"));
        let res = renderer
            .capture_screenshot(crate::CaptureOptions {
                base_url: "http://127.0.0.1:4477".to_owned(),
                canvas_id: Some(loaded.id.clone()),
                canvas: Some(loaded),
                node_id: None,
                direct_node: None,
                width: Some(640),
                height: Some(400),
                box_rect: None,
            })
            .await
            .unwrap();
        assert_eq!(&res.png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(res.viewport, (640, 400));
        renderer.shutdown().await;
    }
}
