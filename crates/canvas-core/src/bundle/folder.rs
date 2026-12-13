//! Portable `.canvas.json` folder snapshots.

use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

use super::{FolderLoadError, SavedCanvasFile, safe_file_id};
use crate::error::{Error, Result};
use crate::model::ImportedCanvas;
use crate::store::{CanvasStore, now_rfc3339};

/// Save canvases to `folder` as portable `.canvas.json` files.
///
/// # Errors
///
/// Returns [`Error::NotFound`] or IO/JSON errors.
pub fn save_to_folder(
    store: &mut CanvasStore,
    folder: &Path,
    canvas_ids: Option<&[String]>,
    session: Option<&str>,
) -> Result<Vec<SavedCanvasFile>> {
    std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, e))?;

    let ids: Vec<String> = match canvas_ids {
        Some(list) if !list.is_empty() => {
            let mut seen = HashSet::new();
            list.iter()
                .filter(|id| seen.insert((*id).clone()))
                .cloned()
                .collect()
        }
        _ => store
            .list_canvases(session.or(Some("*")))
            .into_iter()
            .map(|c| c.id)
            .collect(),
    };

    let exported_at = now_rfc3339();
    let mut saved = Vec::with_capacity(ids.len());
    for id in ids {
        let canvas = store.get_canvas(&id)?.clone();
        let file = folder.join(format!("{}.canvas.json", safe_file_id(&canvas.id)));
        let wrapper = serde_json::json!({
            "format": "agent-canvas",
            "version": 1,
            "exportedAt": exported_at,
            "canvas": canvas,
        });
        let text = serde_json::to_string_pretty(&wrapper).map_err(|e| Error::json(&file, e))?;
        std::fs::write(&file, text).map_err(|e| Error::io(&file, e))?;
        saved.push(SavedCanvasFile {
            id: canvas.id,
            name: canvas.name,
            file,
        });
    }
    Ok(saved)
}

/// Load every `.canvas.json` file in `folder` as new canvases with remapped ids.
///
/// # Errors
///
/// Returns [`Error::BadRequest`] when the folder is missing or has no valid `.canvas.json` files.
pub fn load_from_folder(
    store: &mut CanvasStore,
    folder: &Path,
    name_prefix: &str,
    session: Option<&str>,
) -> Result<(Vec<ImportedCanvas>, Vec<FolderLoadError>)> {
    let entries = std::fs::read_dir(folder).map_err(|_| {
        Error::bad_request(format!(
            "folder not found or unreadable: {}",
            folder.display()
        ))
    })?;

    let mut files: Vec<String> = entries
        .filter_map(std::result::Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.to_ascii_lowercase()
                .ends_with(".canvas.json")
                .then_some(name)
        })
        .collect();
    files.sort();

    if files.is_empty() {
        return Err(Error::bad_request(format!(
            "no .canvas.json files in {}",
            folder.display()
        )));
    }

    let mut snapshots = Vec::new();
    let mut errors = Vec::new();
    for file in files {
        let path = folder.join(&file);
        let parsed: std::result::Result<Value, String> = (|| {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let raw: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let canvas = if raw.get("format").and_then(Value::as_str) == Some("agent-canvas") {
                raw.get("canvas").cloned().unwrap_or(Value::Null)
            } else {
                raw
            };
            let Some(obj) = canvas.as_object() else {
                return Err("not an Agent Canvas file".to_owned());
            };
            if !obj.get("nodes").is_some_and(Value::is_array)
                || !obj.get("edges").is_some_and(Value::is_array)
            {
                return Err("not an Agent Canvas file".to_owned());
            }
            Ok(canvas)
        })();
        match parsed {
            Ok(snap) => snapshots.push(snap),
            Err(err) => errors.push(FolderLoadError { file, error: err }),
        }
    }

    if snapshots.is_empty() {
        return Err(Error::bad_request(format!(
            "no valid canvas files in {}",
            folder.display()
        )));
    }

    let imported = store.import_canvas_snapshots(&snapshots, name_prefix, session)?;
    Ok((imported, errors))
}

#[cfg(test)]
mod tests {
    use super::{load_from_folder, save_to_folder};
    use crate::model::{CanvasMode, NodeKind};
    use crate::store::{AddNodeInput, CanvasStore};

    #[test]
    fn saves_and_loads_folder_snapshots() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        let backup_dir = tmp.path().join("backup");
        let mut store = CanvasStore::open(&data_dir).unwrap();
        let c = store
            .create_canvas("Folder Test", CanvasMode::Board, None, None)
            .unwrap();
        store
            .add_node(
                &c.id,
                AddNodeInput {
                    kind: Some(NodeKind::Note),
                    content: Some("hello".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();

        let saved = save_to_folder(
            &mut store,
            &backup_dir,
            Some(std::slice::from_ref(&c.id)),
            None,
        )
        .unwrap();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].file.exists());

        let (imported, errors) =
            load_from_folder(&mut store, &backup_dir, "restored-", None).unwrap();
        assert_eq!(errors, []);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].name, "restored-Folder Test");
        assert_ne!(imported[0].id, c.id);
    }
}
