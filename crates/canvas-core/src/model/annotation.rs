//! Annotation mark and batch data types (no `impl` blocks).

use serde::{Deserialize, Serialize};

/// A mark a person left on a canvas for the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    /// Stable identifier.
    pub id: String,
    /// What kind of mark it is.
    pub kind: AnnotationKind,
    /// The comment, for a pin; the text, for a label. Empty for drawings.
    pub text: String,
    /// The node the mark is attached to. It moves with the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    /// Position relative to the node when `node_id` is set.
    pub x: f64,
    /// Position relative to the node when `node_id` is set.
    pub y: f64,
    /// Absolute position, kept for when the node is gone.
    pub ax: f64,
    /// Absolute position, kept for when the node is gone.
    pub ay: f64,
    /// The size of a rectangle.
    pub w: f64,
    /// The size of a rectangle.
    pub h: f64,
    /// The end of an arrow, relative to `x`, `y`.
    pub dx: f64,
    /// The end of an arrow, relative to `x`, `y`.
    pub dy: f64,
    /// The points of a freehand stroke, relative to `x`, `y`: `x0, y0, x1, y1, …`.
    pub points: Vec<f64>,
    /// `#rrggbb`, or a plain colour name.
    pub color: String,
    /// Where the mark is in its life.
    pub status: AnnotationStatus,
    /// The agent's answer, shown on the mark.
    pub reply: String,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339.
    pub updated_at: String,
}

/// What kind of mark an annotation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationKind {
    /// A numbered pin with a comment.
    Pin,
    /// A text label.
    Text,
    /// A freehand stroke.
    Stroke,
    /// An arrow.
    Arrow,
    /// A rectangle.
    Rect,
}

/// Where an annotation is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationStatus {
    /// Not handed to the agent yet.
    #[default]
    Open,
    /// With the agent.
    Sent,
    /// Done, and hidden.
    Resolved,
}

/// One hand-off of annotations to the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationBatch {
    /// Stable identifier.
    pub id: String,
    /// The annotations handed over.
    pub annotation_ids: Vec<String>,
    /// The note that went with them.
    pub message: String,
    /// RFC 3339.
    pub at: String,
}

/// Annotation enriched with its owning canvas id and name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationView {
    /// The annotation itself.
    #[serde(flatten)]
    pub annotation: Annotation,
    /// Owning canvas id.
    pub canvas_id: String,
    /// Owning canvas name.
    pub canvas_name: String,
}
