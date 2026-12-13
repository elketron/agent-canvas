//! Supported UML code generation languages.

use serde::{Deserialize, Serialize};

/// Target language for UML code generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UmlLanguage {
    /// TypeScript classes, interfaces, enums, and transition tables.
    #[default]
    Typescript,
    /// Python dataclasses, enums, and transition dictionaries.
    Python,
}

impl UmlLanguage {
    /// Language identifier string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Typescript => "typescript",
            Self::Python => "python",
        }
    }
}
