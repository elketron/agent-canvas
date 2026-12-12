//! Canvas interaction modes.

use serde::{Deserialize, Serialize};

/// How a canvas is worked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanvasMode {
    /// An infinite board of mockups, notes and cards.
    #[default]
    Board,
    /// A diagram of cards and arrows, with walkthroughs.
    Diagram,
    /// A docked workspace of live, interactive boards.
    Ui,
    /// A UML model.
    Uml,
}

impl CanvasMode {
    /// The mode's name, as it is written in a file.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::Diagram => "diagram",
            Self::Ui => "ui",
            Self::Uml => "uml",
        }
    }
}
