//! Content-addressed SHA-256 hash value object for rendered node snapshots.

use canvas_core::{MERMAID_THEME, NodeKind};
use sha2::{Digest, Sha256};

/// A validated 64-character lowercase SHA-256 hex digest identifying a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SnapshotHash(String);

impl SnapshotHash {
    /// Parse an untrusted hash string (e.g. from an HTTP path), accepting only 64 hex chars.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        (trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(trimmed.to_ascii_lowercase()))
    }

    /// Compute the deterministic `sha256(kind, [renderer version, theme,] content, width, height, dpr)` digest.
    #[must_use]
    pub fn compute(kind: NodeKind, content: &str, width: u32, height: u32, dpr: u32) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(kind.label().as_bytes());
        hasher.update(b"\0");
        if kind == NodeKind::Diagram {
            hasher.update(b"mermaid-viewport-v2\0");
            hasher.update(MERMAID_THEME.as_bytes());
            hasher.update(b"\0");
        }
        hasher.update(content.as_bytes());
        hasher.update(b"\0");
        hasher.update(format!("{width}x{height}@{dpr}").as_bytes());
        Self(hex::encode(hasher.finalize()))
    }

    /// Borrow the 64-character hex string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume into the underlying `String`.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use canvas_core::NodeKind;

    use super::SnapshotHash;

    #[test]
    fn validates_and_computes_hashes() {
        let h = SnapshotHash::compute(NodeKind::Html, "<h1>hi</h1>", 960, 640, 2);
        assert_eq!(h.as_str().len(), 64);
        assert_eq!(SnapshotHash::parse(h.as_str()), Some(h));
        assert!(SnapshotHash::parse("../bad").is_none());
    }
}
