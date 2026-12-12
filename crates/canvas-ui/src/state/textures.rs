//! 2× DPR PNG snapshot texture cache for `Html` and `Diagram` nodes.

use std::collections::HashMap;

use canvas_core::Node;
use egui::{ColorImage, TextureFilter, TextureHandle, TextureOptions};

use crate::client::{BackendClient, BackendCommand};

const RETAINED_TEXTURE_BYTES: usize = 256 * 1024 * 1024;

enum TextureEntry {
    Pending {
        rev: u64,
        request_id: u64,
        expected_hash: Option<String>,
    },
    Ready {
        rev: u64,
        hash: Option<String>,
        handle: TextureHandle,
        last_used: u64,
    },
    Failed(u64),
}

/// Manages asynchronous PNG texture downloads and [`egui::TextureHandle`] uploads.
#[derive(Default)]
pub struct TextureCache {
    entries: HashMap<String, TextureEntry>,
    clock: u64,
}

impl std::fmt::Debug for TextureCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureCache")
            .field("count", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl TextureCache {
    /// Create an empty texture cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear textures when the backend restarts.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Keep recently used previews warm when leaving a canvas.
    pub fn trim(&mut self) {
        let mut ready = Vec::new();
        let mut bytes = 0;
        for (id, entry) in &self.entries {
            if let TextureEntry::Ready {
                handle, last_used, ..
            } = entry
            {
                let size = handle.byte_size();
                bytes += size;
                ready.push((*last_used, size, id.clone()));
            }
        }
        ready.sort_unstable_by_key(|(last_used, _, _)| *last_used);
        for (_, size, id) in ready {
            if bytes <= RETAINED_TEXTURE_BYTES {
                break;
            }
            self.entries.remove(&id);
            bytes -= size;
        }
        self.retry_failed();
    }

    /// Return the current preview or schedule its download.
    pub fn get_or_request(
        &mut self,
        node: &Node,
        client: &BackendClient,
    ) -> Option<&TextureHandle> {
        use std::collections::hash_map::Entry;

        self.clock += 1;
        let rev = node.rev;
        let pending = TextureEntry::Pending {
            rev,
            request_id: self.clock,
            expected_hash: None,
        };
        match self.entries.entry(node.id.clone()) {
            Entry::Occupied(entry) => {
                let entry = entry.into_mut();
                let cached_rev = match entry {
                    TextureEntry::Ready { rev, .. }
                    | TextureEntry::Pending { rev, .. }
                    | TextureEntry::Failed(rev) => *rev,
                };
                if cached_rev == rev {
                    if let TextureEntry::Ready {
                        handle, last_used, ..
                    } = entry
                    {
                        *last_used = self.clock;
                        return Some(handle);
                    }
                    return None;
                }
                *entry = pending;
            }
            Entry::Vacant(entry) => {
                entry.insert(pending);
            }
        }
        client.send(BackendCommand::FetchTexture {
            node_id: node.id.clone(),
            request_id: self.clock,
        });
        None
    }

    #[must_use]
    pub fn failed(&self, node: &Node) -> bool {
        matches!(self.entries.get(&node.id), Some(TextureEntry::Failed(rev)) if *rev == node.rev)
    }

    pub fn snapshot_available(&mut self, node_id: &str, rev: u64, hash: String) {
        let discard = match self.entries.get_mut(node_id) {
            Some(TextureEntry::Ready {
                rev: cached,
                hash: current,
                ..
            }) => *cached == rev && current.as_ref() != Some(&hash),
            Some(TextureEntry::Pending {
                rev: cached,
                expected_hash,
                ..
            }) if *cached == rev => {
                *expected_hash = Some(hash);
                false
            }
            Some(TextureEntry::Failed(cached)) => *cached == rev,
            _ => false,
        };
        if discard {
            self.entries.remove(node_id);
        }
    }

    pub fn retry_failed(&mut self) {
        self.entries
            .retain(|_, entry| !matches!(entry, TextureEntry::Failed(_)));
    }

    /// Upload the decoded result if the request is still current.
    pub fn finish_request(
        &mut self,
        ctx: &egui::Context,
        node_id: &str,
        request_id: u64,
        image: Option<ColorImage>,
        hash: Option<String>,
    ) {
        let Some(TextureEntry::Pending {
            rev,
            request_id: pending,
            expected_hash,
        }) = self.entries.get(node_id)
        else {
            return;
        };
        if *pending != request_id {
            return;
        }
        if let Some(expected) = expected_hash
            && hash.as_ref() != Some(expected)
        {
            self.entries.remove(node_id);
            return;
        }
        let rev = *rev;
        let entry = if let Some(image) = image {
            let handle = ctx.load_texture(
                format!("node-tex-{node_id}-{request_id}"),
                image,
                TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
            );
            TextureEntry::Ready {
                rev,
                hash,
                handle,
                last_used: self.clock,
            }
        } else {
            TextureEntry::Failed(rev)
        };
        self.entries.insert(node_id.to_owned(), entry);
    }
}
