//! Read-only canvas source trait and JSON file parsers.

use std::path::Path;

use serde_json::Value;

use crate::error::{Error, Result};
use crate::model::Canvas;

/// A place canvases are read from.
pub trait CanvasSource: Send + Sync + std::fmt::Debug {
    /// Every canvas the source holds, most recently updated first.
    ///
    /// # Errors
    ///
    /// When the source itself cannot be read. A single file that does not parse is skipped rather
    /// than failing the listing.
    fn canvases(&self) -> Result<Vec<Canvas>>;
}

/// Read one canvas file.
///
/// # Errors
///
/// When the file cannot be read, or is not a canvas.
pub fn read(path: &Path) -> Result<Canvas> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    parse(&text).map_err(|e| Error::json(path, e))
}

/// Parse a canvas file: a bare canvas, or a portable snapshot wrapping one in
/// `{ format: "agent-canvas", version, exportedAt, canvas }`.
///
/// # Errors
///
/// When the text is not JSON, or is not a canvas.
pub fn parse(text: &str) -> std::result::Result<Canvas, serde_json::Error> {
    let value: Value = serde_json::from_str(text)?;
    let canvas = match value.get("format").and_then(Value::as_str) {
        Some("agent-canvas") => value.get("canvas").cloned().unwrap_or(Value::Null),
        _ => value,
    };
    serde_json::from_value(canvas)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn reads_a_bare_canvas_and_a_wrapped_snapshot() {
        let bare = r#"{"id":"a","name":"A","createdAt":"2026-01-01T00:00:00.000Z",
            "updatedAt":"2026-01-01T00:00:00.000Z","nodes":[],"edges":[]}"#;
        let wrapped =
            format!(r#"{{"format":"agent-canvas","version":1,"exportedAt":"x","canvas":{bare}}}"#);

        assert_eq!(parse(bare).unwrap().id, "a");
        assert_eq!(parse(&wrapped).unwrap(), parse(bare).unwrap());
    }

    #[test]
    fn fields_this_model_does_not_know_are_kept() {
        let text = r#"{"id":"a","name":"A","createdAt":"x","updatedAt":"x","nodes":[],"edges":[],
            "futureField":{"nested":true}}"#;
        let canvas = parse(text).unwrap();
        assert_eq!(canvas.extra["futureField"]["nested"], true);

        let written = serde_json::to_value(&canvas).unwrap();
        assert_eq!(written["futureField"]["nested"], true);
    }
}
