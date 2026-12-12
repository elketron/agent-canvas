//! Content-hash PNG cache (`cache/<sha256>.png`) for HTML and Mermaid board snapshots.

use std::path::{Path, PathBuf};

use crate::snapshot_hash::SnapshotHash;

/// Disk cache mapping [`SnapshotHash`] keys to rendered PNG bytes.
#[derive(Debug, Clone)]
pub struct RenderCache {
    dir: PathBuf,
}

impl RenderCache {
    /// Store cached PNGs under `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Cache directory path.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Path to the PNG file for `hash`.
    #[must_use]
    pub fn path_for(&self, hash: &SnapshotHash) -> PathBuf {
        self.dir.join(format!("{}.png", hash.as_str()))
    }

    /// Read a cached PNG if present.
    #[must_use]
    pub fn get(&self, hash: &SnapshotHash) -> Option<Vec<u8>> {
        std::fs::read(self.path_for(hash)).ok()
    }

    /// Write a rendered PNG into the cache atomically.
    ///
    /// # Errors
    ///
    /// When the cache directory or PNG file cannot be written.
    pub fn put(&self, hash: &SnapshotHash, png: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let target = self.path_for(hash);
        let tmp = self
            .dir
            .join(format!(".{}.{}.tmp", hash.as_str(), std::process::id()));
        std::fs::write(&tmp, png)?;
        std::fs::rename(tmp, target)
    }
}

#[cfg(test)]
mod tests {
    use canvas_core::NodeKind;

    use super::RenderCache;
    use crate::snapshot_hash::SnapshotHash;

    #[test]
    fn caches_png_bytes_by_snapshot_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = RenderCache::new(tmp.path());

        let k1 = SnapshotHash::compute(NodeKind::Html, "<h1>hi</h1>", 960, 640, 2);
        let k2 = SnapshotHash::compute(NodeKind::Html, "<h1>hi</h1>", 960, 640, 2);
        let k3 = SnapshotHash::compute(NodeKind::Html, "<h1>hi!</h1>", 960, 640, 2);
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert!(cache.get(&k1).is_none());

        cache.put(&k1, b"png-bytes").unwrap();
        assert_eq!(cache.get(&k1).as_deref(), Some(b"png-bytes".as_slice()));
    }
}
