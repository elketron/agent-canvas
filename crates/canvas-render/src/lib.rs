//! Warm headless Chromium CDP renderer, 2× DPR PNG snapshot cache, and screenshot capture
//! for `agent-canvas`.
//!
//! Renders HTML+CSS mockups and Mermaid diagrams asynchronously to cached PNGs (`cache/<sha256>.png`)
//! so `agent-canvas`'s native egui frontend needs no embedded web view.

pub mod browser;
pub mod cache;
mod canvas_doc;
pub mod cdp;
pub mod error;
pub mod renderer;
pub mod snapshot_hash;
pub mod types;

pub use cache::RenderCache;
pub use error::{Error, Result};
pub use renderer::HeadlessRenderer;
pub use snapshot_hash::SnapshotHash;
pub use types::{CaptureOptions, CaptureResult, SnapshotOutput, WorldBox};
