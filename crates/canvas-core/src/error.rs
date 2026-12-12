//! Errors produced while reading, validating, or writing canvas state.

use std::path::PathBuf;

/// Result alias for `canvas-core`.
pub type Result<T> = std::result::Result<T, Error>;

/// Failure reading, validating, or updating a canvas store.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Filesystem failure at `path`.
    #[error("{}: {source}", path.display())]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying IO error.
        #[source]
        source: std::io::Error,
    },
    /// JSON decoding failure at `path`.
    #[error("{}: {source}", path.display())]
    Json {
        /// Path that failed to parse.
        path: PathBuf,
        /// Underlying JSON error.
        #[source]
        source: serde_json::Error,
    },
    /// Requested entity does not exist (HTTP 404).
    #[error("{0}")]
    NotFound(String),
    /// Invalid input or invariant violation (HTTP 400).
    #[error("{0}")]
    BadRequest(String),
    /// Duplicate or conflicting state (HTTP 409).
    #[error("{0}")]
    Conflict(String),
    /// Size or count cap exceeded (HTTP 413).
    #[error("{0}")]
    PayloadTooLarge(String),
}

impl Error {
    /// Wrap an IO error with its path.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// Wrap a JSON error with its path.
    pub fn json(path: impl Into<PathBuf>, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.into(),
            source,
        }
    }

    /// Construct a 404 Not Found error.
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }

    /// Construct a 400 Bad Request error.
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self::BadRequest(msg.into())
    }

    /// Construct a 409 Conflict error.
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }

    /// Construct a 413 Payload Too Large error.
    pub fn payload_too_large(msg: impl Into<String>) -> Self {
        Self::PayloadTooLarge(msg.into())
    }

    /// HTTP status code corresponding to this error.
    #[must_use]
    pub fn status_code(&self) -> u16 {
        match self {
            Self::NotFound(_) => 404,
            Self::BadRequest(_) => 400,
            Self::Conflict(_) => 409,
            Self::PayloadTooLarge(_) => 413,
            Self::Io { .. } | Self::Json { .. } => 500,
        }
    }
}
