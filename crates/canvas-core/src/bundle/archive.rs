//! Export and import of `.acanvas` zip bundles.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::zip::{bad_bundle, read_zip, write_zip};
use super::{
    BUNDLE_FORMAT, BUNDLE_VERSION, ExportedBundle, ImportedBundle, Manifest, ManifestCanvas,
    safe_file_id,
};
use crate::error::{Error, Result};
use crate::model::AnnotationStatus;
use crate::store::{CanvasStore, now_rfc3339};

/// Export `canvas_ids` and all connected canvases into an in-memory `.acanvas` zip bundle.
///
/// # Errors
///
/// Returns [`Error::BadRequest`] when `canvas_ids` is empty, [`Error::NotFound`] if any canvas is
/// missing, or encoding errors.
pub fn export_bundle(
    store: &mut CanvasStore,
    canvas_ids: &[String],
    include_links: bool,
) -> Result<ExportedBundle> {
    if canvas_ids.is_empty() {
        return Err(Error::bad_request("no canvas to export"));
    }
    let list = store.connected_canvases(canvas_ids, include_links)?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut entries: Vec<ManifestCanvas> = Vec::new();
    let mut used_names = HashSet::new();

    for c in &list {
        let base_stem = safe_file_id(&c.id);
        let mut base = base_stem.clone();
        let mut idx = 2_usize;
        while !used_names.insert(base.clone()) {
            base = format!("{base_stem}-{idx}");
            idx += 1;
        }

        let mut snapshot = c.clone();
        let shared = snapshot.shared.take();
        snapshot.shared_rev = None;
        snapshot.session = None;

        let live_anns: Vec<_> = snapshot
            .annotations
            .take()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.status != AnnotationStatus::Resolved)
            .collect();
        let live_ids: HashSet<String> = live_anns.iter().map(|a| a.id.clone()).collect();
        let live_batches: Vec<_> = snapshot
            .annotation_batches
            .take()
            .unwrap_or_default()
            .into_iter()
            .map(|mut b| {
                b.annotation_ids.retain(|id| live_ids.contains(id));
                b
            })
            .filter(|b| !b.annotation_ids.is_empty())
            .collect();
        snapshot.annotations = (!live_anns.is_empty()).then_some(live_anns);
        snapshot.annotation_batches = (!live_batches.is_empty()).then_some(live_batches);

        let file_path = format!("canvases/{base}.json");
        let canvas_bytes = serde_json::to_vec_pretty(&snapshot)
            .map_err(|e| Error::bad_request(format!("could not encode canvas {}: {e}", c.id)))?;
        files.push((file_path.clone(), canvas_bytes));

        let shared_file = if let Some(shared_map) = shared.filter(|m| !m.is_empty()) {
            let sf = format!("canvases/{base}.shared.json");
            let shared_bytes = serde_json::to_vec_pretty(&shared_map)
                .map_err(|e| Error::bad_request(format!("could not encode shared state: {e}")))?;
            files.push((sf.clone(), shared_bytes));
            Some(sf)
        } else {
            None
        };

        entries.push(ManifestCanvas {
            id: c.id.clone(),
            name: c.name.clone(),
            mode: c.mode().label().to_owned(),
            file: file_path,
            shared_file,
        });
    }

    let manifest = Manifest {
        format: BUNDLE_FORMAT.to_owned(),
        version: BUNDLE_VERSION,
        generator: "agent-canvas".to_owned(),
        exported_at: now_rfc3339(),
        root: list[0].id.clone(),
        canvases: entries,
        assets: Vec::new(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| Error::bad_request(format!("could not encode manifest: {e}")))?;
    files.insert(0, ("manifest.json".to_owned(), manifest_bytes));

    let bytes = write_zip(&files)?;
    Ok(ExportedBundle { bytes, manifest })
}

/// Unpack an `.acanvas` zip bundle in memory and import its canvases as new canvases.
///
/// # Errors
///
/// Returns [`Error::BadRequest`] or [`Error::PayloadTooLarge`] on invalid, unsafe, or oversized
/// bundles.
pub fn import_bundle(
    store: &mut CanvasStore,
    bytes: &[u8],
    name_prefix: &str,
    session: Option<&str>,
) -> Result<ImportedBundle> {
    let files = read_zip(bytes)?;
    let manifest_val = read_json_entry(&files, "manifest.json")?;
    let manifest: Manifest = serde_json::from_value(manifest_val)
        .map_err(|_| bad_bundle("manifest.json is not an Agent Canvas manifest"))?;
    if manifest.format != BUNDLE_FORMAT {
        return Err(bad_bundle("manifest.json is not an Agent Canvas manifest"));
    }
    if manifest.version > BUNDLE_VERSION {
        return Err(Error::bad_request(format!(
            "bundle format version {} is newer than this canvas understands ({BUNDLE_VERSION}); update Agent Canvas",
            manifest.version
        )));
    }
    if manifest.canvases.is_empty() {
        return Err(bad_bundle("the manifest lists no canvases"));
    }

    let mut snapshots = Vec::with_capacity(manifest.canvases.len());
    for entry in &manifest.canvases {
        let mut canvas_val = read_json_entry(&files, &entry.file)?;
        let Some(obj) = canvas_val.as_object_mut() else {
            return Err(bad_bundle(&format!("\"{}\" is not a canvas", entry.file)));
        };
        if !obj.get("nodes").is_some_and(Value::is_array)
            || !obj.get("edges").is_some_and(Value::is_array)
        {
            return Err(bad_bundle(&format!("\"{}\" is not a canvas", entry.file)));
        }
        if !entry.id.is_empty() {
            obj.insert("id".to_owned(), Value::String(entry.id.clone()));
        }
        if let Some(sf) = &entry.shared_file {
            let shared_val = read_json_entry(&files, sf)?;
            obj.insert("shared".to_owned(), shared_val);
        }
        snapshots.push(canvas_val);
    }

    let imported = store.import_canvas_snapshots(&snapshots, name_prefix, session)?;
    let root = imported
        .iter()
        .find(|c| c.original_id == manifest.root)
        .or_else(|| imported.first())
        .map_or_default(|c| c.id.clone());

    Ok(ImportedBundle {
        imported,
        root,
        manifest,
    })
}

fn read_json_entry(files: &HashMap<String, Vec<u8>>, name: &str) -> Result<Value> {
    let data = files
        .get(name)
        .ok_or_else(|| bad_bundle(&format!("\"{name}\" is missing")))?;
    let text = std::str::from_utf8(data)
        .map_err(|_| bad_bundle(&format!("\"{name}\" is not valid UTF-8")))?;
    serde_json::from_str(text).map_err(|_| bad_bundle(&format!("\"{name}\" is not valid JSON")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{export_bundle, import_bundle};
    use crate::bundle::zip::{read_zip, write_zip};
    use crate::model::{CanvasMode, NodeKind};
    use crate::store::{AddNodeInput, CanvasStore};

    #[test]
    fn round_trips_bundle_with_fresh_ids_and_shared_state() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();

        let root = store
            .create_canvas("Bundle Root", CanvasMode::Ui, None, None)
            .unwrap();
        let sub = store
            .create_canvas("Bundle Sub", CanvasMode::Diagram, Some(&root.id), None)
            .unwrap();
        let linked = store
            .create_canvas("Bundle Linked", CanvasMode::Board, None, None)
            .unwrap();
        let card = store
            .add_node(
                &root.id,
                AddNodeInput {
                    kind: Some(NodeKind::Card),
                    title: Some("Drill".to_owned()),
                    sub_canvas_id: Some(sub.id.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        let app = store
            .add_node(
                &root.id,
                AddNodeInput {
                    kind: Some(NodeKind::Html),
                    title: Some("App".to_owned()),
                    content: Some("<p>hi</p>".to_owned()),
                    state: Some(json!({"open": true})),
                    ..Default::default()
                },
            )
            .unwrap();
        store.add_edge(&card.id, &app.id, Some("drives")).unwrap();
        store.link_canvases(&root.id, &linked.id, true).unwrap();
        store
            .set_shared(&root.id, &json!({"filters.region": "eu"}), false)
            .unwrap();

        let pin = store
            .add_annotation(
                &root.id,
                &json!({"kind": "pin", "text": "still open", "nodeId": app.id, "x": 10, "y": 10}),
            )
            .unwrap();
        assert_eq!(pin.text, "still open");
        let done = store
            .add_annotation(
                &root.id,
                &json!({"kind": "pin", "text": "done already", "x": 0, "y": 0}),
            )
            .unwrap();
        store
            .update_annotation(&done.id, &json!({"status": "resolved"}))
            .unwrap();

        let exported = export_bundle(&mut store, std::slice::from_ref(&root.id), true).unwrap();
        assert_eq!(exported.manifest.canvases.len(), 3);

        let files = read_zip(&exported.bytes).unwrap();
        assert!(files.contains_key("manifest.json"));

        let imported =
            import_bundle(&mut store, &exported.bytes, "copy-", Some("bundle-test")).unwrap();
        assert_eq!(imported.imported.len(), 3);
        let new_root = store.get_canvas(&imported.root).unwrap().clone();
        assert_eq!(new_root.name, "copy-Bundle Root");
        assert_eq!(new_root.session.as_deref(), Some("bundle-test"));
        assert_eq!(
            store.get_shared(&new_root.id).unwrap().1.get("filters.region"),
            Some(&json!("eu"))
        );
        assert_eq!(new_root.annotations.as_ref().unwrap().len(), 1);
        assert_eq!(new_root.annotations.as_ref().unwrap()[0].text, "still open");
    }

    #[test]
    fn refuses_unsafe_zip_paths_and_future_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = CanvasStore::open(tmp.path()).unwrap();
        let canvas = br#"{"id":"a","name":"A","nodes":[],"edges":[]}"#.to_vec();

        let evil = write_zip(&[("../evil.json".to_owned(), canvas.clone())]).unwrap();
        assert!(import_bundle(&mut store, &evil, "", None).is_err());

        let future_manifest = br#"{"format":"agent-canvas-bundle","version":99,"generator":"x","exportedAt":"x","root":"a","canvases":[{"id":"a","name":"A","mode":"board","file":"canvases/a.json"}],"assets":[]}"#.to_vec();
        let future = write_zip(&[
            ("manifest.json".to_owned(), future_manifest),
            ("canvases/a.json".to_owned(), canvas),
        ])
        .unwrap();
        assert!(import_bundle(&mut store, &future, "", None).is_err());
    }
}
