//! Node kind variants and defaults.

use serde::{Deserialize, Serialize};

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    /// An HTML+CSS mockup or live app.
    Html,
    /// A sandboxed Lua 5.4 interactive UI board (`mode = "ui"`).
    Ui,
    /// A Mermaid diagram.
    Diagram,
    /// A Markdown sticky note.
    Note,
    /// A plain rectangle with a centered text label.
    Box,
    /// A compact card: a badge, a title, a line of detail.
    Card,
    /// A frame around other nodes.
    Group,
}

impl NodeKind {
    /// Default `(width, height)` in canvas pixels for a new node of this kind.
    #[must_use]
    pub const fn default_size(self) -> (f64, f64) {
        match self {
            Self::Html => (960.0, 640.0),
            Self::Ui => (520.0, 660.0),
            Self::Diagram => (720.0, 480.0),
            Self::Note => (300.0, 220.0),
            Self::Box => (160.0, 80.0),
            Self::Card => (260.0, 118.0),
            Self::Group => (620.0, 360.0),
        }
    }

    /// Default title when none is provided.
    #[must_use]
    pub const fn default_title(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Box => "",
            Self::Card => "Node",
            Self::Group => "Subgraph",
            Self::Html | Self::Ui | Self::Diagram => "Untitled",
        }
    }

    /// Lowercase wire name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Ui => "ui",
            Self::Diagram => "diagram",
            Self::Note => "note",
            Self::Box => "box",
            Self::Card => "card",
            Self::Group => "group",
        }
    }
}
