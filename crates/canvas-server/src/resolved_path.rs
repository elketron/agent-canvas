//! Value object for resolving folder paths relative to project root with `~` expansion.

use std::path::{Path, PathBuf};

use crate::error::{ApiError, ApiResult};

/// A filesystem path resolved relative to the project root with `~` expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPath(PathBuf);

impl ResolvedPath {
    /// Parse and resolve `input` relative to `root`, expanding leading `~` / `~/`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] when `input` is missing or blank.
    pub fn resolve(root: &Path, input: Option<&str>) -> ApiResult<Self> {
        let Some(raw) = input.map(str::trim).filter(|s| !s.is_empty()) else {
            return Err(ApiError::bad_request("folder is required"));
        };
        let expanded = if raw == "~" {
            home_dir().unwrap_or_else(|| PathBuf::from("~"))
        } else if let Some(rest) = raw.strip_prefix("~/") {
            home_dir().map_or_else(|| PathBuf::from(raw), |h| h.join(rest))
        } else {
            PathBuf::from(raw)
        };
        if expanded.is_absolute() {
            Ok(Self(expanded))
        } else {
            Ok(Self(root.join(expanded)))
        }
    }

    /// Borrow the resolved `Path`.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Consume into the underlying `PathBuf`.
    #[must_use]
    pub fn into_inner(self) -> PathBuf {
        self.0
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
