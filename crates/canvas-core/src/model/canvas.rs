//! The `Canvas` root struct and its helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::annotation::{Annotation, AnnotationBatch};
use super::canvas_mode::CanvasMode;
use super::diagram::{DockLayout, Edge, Flow};
use super::node::Node;
use super::uml::UmlModel;

/// One canvas: a name, a mode, and everything drawn on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Canvas {
    /// Stable identifier, and the file stem.
    pub id: String,
    /// Shown in the picker. Free text; the id is the slug of it.
    pub name: String,
    /// How the canvas is worked in. Absent means `board`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CanvasMode>,
    /// The workspace the canvas belongs to. Absent means the default workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The docked layout, used in `ui` mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<DockLayout>,
    /// The canvas this one drills down from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_canvas_id: Option<String>,
    /// Guided walkthroughs over the nodes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flows: Option<Vec<Flow>>,
    /// What a person pinned and drew for the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Vec<Annotation>>,
    /// Each time a set of annotations was handed to the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_batches: Option<Vec<AnnotationBatch>>,
    /// The UML model, used in `uml` mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uml: Option<UmlModel>,
    /// Related canvases. Symmetric: stored on both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<String>>,
    /// State every interactive board on the canvas shares, by key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Map<String, Value>>,
    /// Bumps whenever `shared` changes, so boards can order updates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_rev: Option<u64>,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339.
    pub updated_at: String,
    /// Everything on the canvas. Groups come first, so they draw beneath.
    pub nodes: Vec<Node>,
    /// Arrows between nodes.
    pub edges: Vec<Edge>,
    /// Fields this model does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Canvas {
    /// The mode, defaulting to `board` the way the file format does.
    #[must_use]
    pub fn mode(&self) -> CanvasMode {
        self.mode.unwrap_or_default()
    }

    /// The node with this id, if it is on this canvas.
    #[must_use]
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }
}
