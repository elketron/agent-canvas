//! Edges, walkthrough flows, and `ui`-mode dock layout types (no `impl` blocks).

use serde::{Deserialize, Serialize};

/// An arrow from one node to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    /// Stable identifier.
    pub id: String,
    /// The node the arrow starts at.
    pub from: String,
    /// The node the arrow ends at.
    pub to: String,
    /// Drawn at the midpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A guided walkthrough: an ordered path through the nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flow {
    /// Stable identifier; the slug of the name when one is not given.
    pub id: String,
    /// Shown in the flow bar.
    pub name: String,
    /// The steps, in order.
    pub steps: Vec<FlowStep>,
}

/// One step of a walkthrough.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowStep {
    /// The node this step is about.
    pub node_id: String,
    /// What to say about it.
    pub caption: String,
    /// The edges to light up. Empty means the edges touching the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<String>>,
}

/// The docked workspace of `ui` mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockLayout {
    /// The tree of panes. `None` when nothing is docked.
    pub root: Option<DockNode>,
    /// Boards folded onto the shelf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimized: Option<Vec<String>>,
}

/// A node of the dock tree: a split, or a pane of tabs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DockNode {
    /// Panes side by side (`row`) or stacked (`col`).
    Split {
        /// The direction the children are laid out in.
        dir: DockDirection,
        /// The children.
        children: Vec<DockNode>,
        /// Each child's share, as percentages summing to 100.
        sizes: Vec<f64>,
    },
    /// One pane, holding one or more boards as tabs.
    Pane {
        /// Stable identifier.
        id: String,
        /// The nodes on the tabs, in order.
        tabs: Vec<String>,
        /// The tab in front.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<String>,
    },
}

/// The direction a dock split lays its children out in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockDirection {
    /// Side by side.
    Row,
    /// Stacked.
    Col,
}
