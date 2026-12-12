//! Validated key for a canvas's shared UI state store (`canvas.shared`).

use crate::error::{Error, Result};

/// Maximum length of a shared state key, in characters.
pub const MAX_SHARED_KEY_LENGTH: usize = 120;

/// A trimmed, non-empty key (`<= 120` chars, not `"__proto__"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SharedKey(String);

impl SharedKey {
    /// Validate and trim a shared state key.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] when empty, too long, or `"__proto__"`.
    pub fn parse(raw: &str) -> Result<Self> {
        let key = raw.trim();
        if key.is_empty() {
            return Err(Error::bad_request("shared state keys must be non-empty strings"));
        }
        if key.chars().count() > MAX_SHARED_KEY_LENGTH {
            let prefix: String = key.chars().take(40).collect();
            return Err(Error::bad_request(format!(
                "shared state key \"{prefix}…\" is longer than {MAX_SHARED_KEY_LENGTH} characters"
            )));
        }
        if key == "__proto__" {
            return Err(Error::bad_request(
                "shared state key \"__proto__\" is not allowed",
            ));
        }
        Ok(Self(key.to_owned()))
    }

    /// Borrow the validated key string.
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
    use super::SharedKey;

    #[test]
    fn validates_shared_keys() {
        assert_eq!(SharedKey::parse(" filters.region ").unwrap().as_str(), "filters.region");
        assert!(SharedKey::parse("  ").is_err());
        assert!(SharedKey::parse("__proto__").is_err());
        assert!(SharedKey::parse(&"k".repeat(121)).is_err());
    }
}
