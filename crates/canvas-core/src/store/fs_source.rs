//! Filesystem-backed read-only [`CanvasSource`].

use std::path::{Path, PathBuf};

use super::source::{CanvasSource, read};
use crate::error::{Error, Result};
use crate::model::Canvas;

/// One JSON file per canvas in a directory. The file is named after the canvas id, though only
/// the JSON inside is trusted: a file that does not parse is skipped, never deleted.
#[derive(Debug, Clone)]
pub struct FsSource {
    dir: PathBuf,
}

impl FsSource {
    /// Read canvases from `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The directory being read.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl CanvasSource for FsSource {
    fn canvases(&self) -> Result<Vec<Canvas>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Error::io(&self.dir, e)),
        };

        let mut canvases = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| Error::io(&self.dir, e))?;
            let path = entry.path();
            let is_json = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if !path.is_file() || !is_json {
                continue;
            }

            match read(&path) {
                Ok(canvas) => canvases.push(canvas),
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "skipping unreadable canvas");
                }
            }
        }

        canvases.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(canvases)
    }
}

#[cfg(test)]
mod tests {
    use super::FsSource;
    use crate::store::CanvasSource;

    #[test]
    fn a_missing_directory_is_empty_and_a_bad_file_is_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        let source = FsSource::new(tmp.path());
        assert_eq!(source.canvases().unwrap().len(), 0);

        let good = r#"{"id":"a","name":"A","createdAt":"2026-01-02T00:00:00.000Z",
            "updatedAt":"2026-01-02T00:00:00.000Z","nodes":[],"edges":[]}"#;
        let older = r#"{"id":"b","name":"B","createdAt":"2026-01-01T00:00:00.000Z",
            "updatedAt":"2026-01-01T00:00:00.000Z","nodes":[],"edges":[]}"#;
        std::fs::write(tmp.path().join("a.json"), good).unwrap();
        std::fs::write(tmp.path().join("b.json"), older).unwrap();
        std::fs::write(tmp.path().join("c.json"), "{ not json").unwrap();
        std::fs::write(tmp.path().join("notes.txt"), "ignored").unwrap();

        let ids: Vec<String> = source
            .canvases()
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
    }
}
