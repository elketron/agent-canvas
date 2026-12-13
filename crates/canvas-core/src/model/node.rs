//! Canvas node data types (no `impl` blocks).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::node_kind::NodeKind;

/// One thing on a canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    /// Stable identifier.
    pub id: String,
    /// What the node is.
    #[serde(rename = "type")]
    pub kind: NodeKind,
    /// Shown in the header.
    pub title: String,
    /// HTML source, Mermaid source, or Markdown, depending on `kind`.
    pub content: String,
    /// A second line, for cards and groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// The badge text: a layer or category, not a reference to a group node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// `#rrggbb`. The accent of a card or group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A compact tag, shown in a card's footer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    /// The group node this node sits in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Groups only: whether the children are folded away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    /// The canvas this node drills down into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_canvas_id: Option<String>,
    /// An interactive board's own state. Not versioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Value>,
    /// Position and size, in canvas pixels.
    pub x: f64,
    /// Position and size, in canvas pixels.
    pub y: f64,
    /// Position and size, in canvas pixels.
    pub w: f64,
    /// Position and size, in canvas pixels.
    pub h: f64,
    /// Who put it there.
    #[serde(default)]
    pub author: Author,
    /// Bumps when the title, content or card metadata changes; not on a move or a resize.
    #[serde(default = "one")]
    pub rev: u64,
    /// RFC 3339.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339.
    #[serde(default)]
    pub updated_at: String,
    /// Earlier versions of the title and content, newest last.
    #[serde(default)]
    pub history: Vec<Version>,
    /// Fields this model does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

const fn one() -> u64 {
    1
}

/// Who put a node on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    /// An agent, through the tools.
    #[default]
    Agent,
    /// A person, in the canvas.
    User,
}

/// A previous version of a node's title and content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The title before the change.
    pub title: String,
    /// The content before the change.
    pub content: String,
    /// RFC 3339, the node's `updatedAt` before the change.
    pub at: String,
}
