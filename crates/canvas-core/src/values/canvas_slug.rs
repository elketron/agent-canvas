//! URL-safe lowercase slug for canvas and flow identifiers.

/// A normalised lowercase ASCII alphanumeric + `-` identifier (`<= 48` chars, non-empty).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CanvasSlug(String);

impl CanvasSlug {
    /// Convert arbitrary display text into a slug, falling back to `"canvas"` when empty.
    #[must_use]
    pub fn from_text(raw: &str) -> Self {
        let mut out = String::new();
        let mut prev_dash = false;
        for ch in raw.trim().chars() {
            let low = ch.to_ascii_lowercase();
            if low.is_ascii_alphanumeric() {
                out.push(low);
                prev_dash = false;
            } else if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        }
        while out.ends_with('-') {
            out.pop();
        }
        if out.len() > 48 {
            out.truncate(48);
            while out.ends_with('-') {
                out.pop();
            }
        }
        if out.is_empty() {
            Self("canvas".to_owned())
        } else {
            Self(out)
        }
    }

    /// Borrow the slug string.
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
    use super::CanvasSlug;

    #[test]
    fn slugifies_names_and_falls_back() {
        assert_eq!(CanvasSlug::from_text("Store Test!").as_str(), "store-test");
        assert_eq!(CanvasSlug::from_text("   ---   ").as_str(), "canvas");
    }
}
