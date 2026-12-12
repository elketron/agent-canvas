//! Errors produced by `canvas-render`.

/// Result alias for `canvas-render`.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors produced by `canvas-render`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Node kind is not rendered by Chromium (`note`, `card`, `group`).
    #[error("node kind does not render to an HTML/Mermaid snapshot")]
    UnsupportedNodeKind,
    /// No Chromium executable could be found or launched.
    #[error("{0}")]
    Launch(String),
    /// Chrome `DevTools` Protocol error or timeout.
    #[error("{0}")]
    Cdp(String),
    /// Cache or filesystem IO error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
