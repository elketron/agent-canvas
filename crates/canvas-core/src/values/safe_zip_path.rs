//! Safe relative archive path value object for `.acanvas` zip entries.

use crate::error::{Error, Result};

/// A validated relative forward-slash zip entry path without traversal or control characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SafeZipPath(String);

impl SafeZipPath {
    /// Validate a zip entry name against path traversal, drive letters, and control bytes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] when the entry name is unsafe.
    pub fn parse(raw: &str) -> Result<Self> {
        if !Self::is_safe(raw) {
            return Err(Error::bad_request(format!(
                "not a valid .acanvas bundle: unsafe file name \"{raw}\""
            )));
        }
        Ok(Self(raw.to_owned()))
    }

    /// Check whether `name` is a safe zip entry path.
    #[must_use]
    pub fn is_safe(name: &str) -> bool {
        if name.is_empty()
            || name.len() > 512
            || name.starts_with('/')
            || name.contains('\\')
            || name.chars().any(|c| c < '\u{0020}')
        {
            return false;
        }
        let bytes = name.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return false;
        }
        name.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
    }

    /// Borrow the validated path string.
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
    use super::SafeZipPath;

    #[test]
    fn accepts_relative_paths_and_rejects_traversal() {
        assert!(SafeZipPath::parse("canvases/main.json").is_ok());
        assert!(SafeZipPath::parse("../evil.json").is_err());
        assert!(SafeZipPath::parse("/abs.json").is_err());
        assert!(SafeZipPath::parse("C:evil.json").is_err());
        assert!(SafeZipPath::parse("a\\b.json").is_err());
    }
}
