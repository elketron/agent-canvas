//! Value object for `.acanvas` bundle filesystem paths.

use std::path::{Path, PathBuf};

use canvas_core::bundle::BUNDLE_EXTENSION;

use crate::error::ApiResult;
use crate::resolved_path::ResolvedPath;

/// A resolved path guaranteed to end with `.acanvas`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundlePath(PathBuf);

impl BundlePath {
    /// Resolve `input` relative to `root` and append `.acanvas` if absent.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::ApiError`] when `input` is missing or blank.
    pub fn resolve(root: &Path, input: Option<&str>) -> ApiResult<Self> {
        let p = ResolvedPath::resolve(root, input)?.into_inner();
        let lower = p.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(BUNDLE_EXTENSION) {
            Ok(Self(p))
        } else {
            Ok(Self(PathBuf::from(format!(
                "{}{BUNDLE_EXTENSION}",
                p.display()
            ))))
        }
    }

    /// Borrow the resolved `.acanvas` `Path`.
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
