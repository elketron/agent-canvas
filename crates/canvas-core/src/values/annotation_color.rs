//! Safe CSS color value for annotation marks.

use std::sync::LazyLock;

use regex::Regex;

static COLOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    Regex::new(r"^(#[0-9a-fA-F]{3,8}|[a-zA-Z]{3,20})$").expect("valid color regex")
});

const DEFAULT_COLOR: &str = "#e05a5a";

/// A validated `#hex` or plain CSS color name, defaulting to `#e05a5a` for unsafe/invalid inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationColor(String);

impl AnnotationColor {
    /// Parse a color string, falling back to `#e05a5a` if empty or potentially unsafe.
    #[must_use]
    pub fn parse_or_default(raw: Option<&str>) -> Self {
        let valid = raw
            .map(str::trim)
            .filter(|s| !s.is_empty() && COLOR_RE.is_match(s));
        Self(valid.unwrap_or(DEFAULT_COLOR).to_owned())
    }

    /// Borrow the color string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume into the underlying `String`.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::AnnotationColor;

    #[test]
    fn keeps_plain_hex_and_names_and_rejects_injection() {
        assert_eq!(AnnotationColor::parse_or_default(Some("#3a7")).as_str(), "#3a7");
        assert_eq!(AnnotationColor::parse_or_default(Some("coral")).as_str(), "coral");
        assert_eq!(
            AnnotationColor::parse_or_default(Some("red\"/><img src=x>")).as_str(),
            "#e05a5a"
        );
        assert_eq!(AnnotationColor::parse_or_default(None).as_str(), "#e05a5a");
    }
}
