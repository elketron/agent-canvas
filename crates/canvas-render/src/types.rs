//! Pure request/response DTOs for `canvas-render` (no `impl` blocks).

use canvas_core::{Canvas, Node};
use serde::{Deserialize, Serialize};

use crate::snapshot_hash::SnapshotHash;

/// A rendered PNG snapshot for a node.
#[derive(Debug, Clone)]
pub struct SnapshotOutput {
    /// Content hash (`sha256`).
    pub hash: SnapshotHash,
    /// PNG bytes (at `dpr`× resolution).
    pub png: Vec<u8>,
    /// Whether this came directly from disk cache.
    pub cached: bool,
}

/// World-space bounding box for annotation screenshots.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WorldBox {
    /// Left coordinate.
    pub x: f64,
    /// Top coordinate.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// Options for [`crate::HeadlessRenderer::capture_screenshot`].
#[derive(Debug, Clone)]
pub struct CaptureOptions {
    /// Server base URL (e.g. `http://127.0.0.1:4477`).
    pub base_url: String,
    /// Optional target canvas id.
    pub canvas_id: Option<String>,
    /// Loaded canvas data to compose when capturing a canvas, non-HTML node, or annotation box.
    pub canvas: Option<Canvas>,
    /// Optional target node id.
    pub node_id: Option<String>,
    /// Optional direct node snapshot fallback when capturing a single HTML/diagram node.
    pub direct_node: Option<Node>,
    /// Viewport width in CSS pixels (default 1440).
    pub width: Option<u32>,
    /// Viewport height in CSS pixels (default 900).
    pub height: Option<u32>,
    /// Optional world-space box for annotation screenshots.
    pub box_rect: Option<WorldBox>,
}

/// Result returned by [`crate::HeadlessRenderer::capture_screenshot`].
#[derive(Debug, Clone)]
pub struct CaptureResult {
    /// PNG image bytes.
    pub png: Vec<u8>,
    /// `"open-tab"` or `"headless"`.
    pub source: String,
    /// CDP endpoint used when `source == "open-tab"`.
    pub cdp_url: Option<String>,
    /// Resolved canvas id.
    pub canvas_id: String,
    /// Target node id if any.
    pub node_id: Option<String>,
    /// Page URL captured.
    pub url: String,
    /// Viewport width/height.
    pub viewport: (u32, u32),
}
