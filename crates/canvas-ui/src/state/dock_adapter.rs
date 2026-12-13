//! Pure conversions between `canvas_core::DockLayout` and `aether_components::DockTree`.

use aether_components::{DockSplitDir, DockTree, DockTreeNode};
use canvas_core::{DockDirection, DockLayout, DockNode, Node, NodeKind};

/// Extract dockable `(node_id, preferred_width)` pairs (skipping `Group` nodes unless only groups exist).
#[must_use]
pub fn dockable_items(nodes: &[Node]) -> Vec<(String, f64)> {
    let non_groups: Vec<(String, f64)> = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::Group)
        .map(|n| (n.id.clone(), n.w.max(200.0)))
        .collect();
    if non_groups.is_empty() {
        nodes.iter().map(|n| (n.id.clone(), n.w.max(200.0))).collect()
    } else {
        non_groups
    }
}

/// Convert a persisted [`DockLayout`] into an [`aether_components::DockTree`] normalized against `nodes`.
#[must_use]
pub fn to_dock_tree(layout: Option<&DockLayout>, nodes: &[Node]) -> DockTree {
    let items = dockable_items(nodes);
    let raw = match layout {
        Some(l) => DockTree {
            root: l.root.as_ref().map(node_to_tree),
            minimized: l.minimized.clone().unwrap_or_default(),
        },
        None => DockTree::default(),
    };
    raw.normalize(&items)
}

/// Convert an [`aether_components::DockTree`] back into a serializable [`DockLayout`].
#[must_use]
pub fn from_dock_tree(tree: &DockTree) -> DockLayout {
    DockLayout {
        root: tree.root.as_ref().map(tree_to_node),
        minimized: (!tree.minimized.is_empty()).then(|| tree.minimized.clone()),
    }
}

fn node_to_tree(node: &DockNode) -> DockTreeNode {
    match node {
        DockNode::Split {
            dir,
            children,
            sizes,
        } => DockTreeNode::Split {
            dir: match dir {
                DockDirection::Row => DockSplitDir::Row,
                DockDirection::Col => DockSplitDir::Col,
            },
            children: children.iter().map(node_to_tree).collect(),
            sizes: sizes.clone(),
        },
        DockNode::Pane { id, tabs, active } => DockTreeNode::Pane {
            id: id.clone(),
            tabs: tabs.clone(),
            active: active.clone(),
        },
    }
}

fn tree_to_node(node: &DockTreeNode) -> DockNode {
    match node {
        DockTreeNode::Split {
            dir,
            children,
            sizes,
        } => DockNode::Split {
            dir: match dir {
                DockSplitDir::Row => DockDirection::Row,
                DockSplitDir::Col => DockDirection::Col,
            },
            children: children.iter().map(tree_to_node).collect(),
            sizes: sizes.clone(),
        },
        DockTreeNode::Pane { id, tabs, active } => DockNode::Pane {
            id: id.clone(),
            tabs: tabs.clone(),
            active: active.clone(),
        },
    }
}
