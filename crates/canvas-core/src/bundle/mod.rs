//! `.acanvas` zip bundles and portable `.canvas.json` folder snapshots.

pub mod archive;
pub mod folder;
pub mod zip;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::ImportedCanvas;

pub use archive::{export_bundle, import_bundle};
pub use folder::{load_from_folder, save_to_folder};
pub use zip::{read_zip, write_zip};

/// Format identifier written into `manifest.json`.
pub const BUNDLE_FORMAT: &str = "agent-canvas-bundle";
/// Supported `.acanvas` format version.
pub const BUNDLE_VERSION: u32 = 1;
/// File extension for bundles.
pub const BUNDLE_EXTENSION: &str = ".acanvas";

/// One canvas entry in `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestCanvas {
    /// Original canvas id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Canvas mode label.
    pub mode: String,
    /// Path inside the zip archive.
    pub file: String,
    /// Optional shared UI state JSON path inside the zip archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_file: Option<String>,
}

/// Top-level `manifest.json` inside an `.acanvas` bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Must equal [`BUNDLE_FORMAT`].
    pub format: String,
    /// Format version.
    pub version: u32,
    /// Producer identifier.
    pub generator: String,
    /// RFC 3339 export timestamp.
    pub exported_at: String,
    /// Root canvas id.
    pub root: String,
    /// Included canvases.
    pub canvases: Vec<ManifestCanvas>,
    /// Reserved asset paths.
    #[serde(default)]
    pub assets: Vec<String>,
}

/// Result of exporting an `.acanvas` bundle.
#[derive(Debug, Clone)]
pub struct ExportedBundle {
    /// Raw zip bytes.
    pub bytes: Vec<u8>,
    /// Parsed manifest.
    pub manifest: Manifest,
}

/// Result of importing an `.acanvas` bundle.
#[derive(Debug, Clone)]
pub struct ImportedBundle {
    /// Newly created canvases in the store.
    pub imported: Vec<ImportedCanvas>,
    /// Newly created id corresponding to `manifest.root`.
    pub root: String,
    /// Parsed bundle manifest.
    pub manifest: Manifest,
}

/// One saved `.canvas.json` file entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCanvasFile {
    /// Canvas id.
    pub id: String,
    /// Canvas name.
    pub name: String,
    /// Destination file path.
    pub file: PathBuf,
}

/// One error encountered while loading a `.canvas.json` folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderLoadError {
    /// File name inside the folder.
    pub file: String,
    /// Human-readable error message.
    pub error: String,
}

pub(super) fn safe_file_id(id: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "canvas".to_owned()
    } else {
        trimmed.to_owned()
    }
}
