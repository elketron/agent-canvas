//! Size-bounded, JSON-normalised live application state (`<= 128 KB`).

use serde_json::Value;

use crate::error::{Error, Result};

/// Maximum serialized size of one board's live state (128 KB).
pub const MAX_STATE_BYTES: usize = 128 * 1024;

/// A JSON value validated and normalised to fit within [`MAX_STATE_BYTES`].
#[derive(Debug, Clone, PartialEq)]
pub struct AppStateValue(Value);

impl AppStateValue {
    /// Validate and JSON-normalise `value`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadRequest`] if not JSON-serialisable or [`Error::PayloadTooLarge`] if
    /// larger than 128 KB.
    pub fn parse(value: &Value) -> Result<Self> {
        let json = serde_json::to_string(value)
            .map_err(|_| Error::bad_request("state must be JSON-serialisable"))?;
        if json.len() > MAX_STATE_BYTES {
            return Err(Error::payload_too_large(format!(
                "state is {} KB, limit is {} KB",
                (json.len() + 512) / 1024,
                MAX_STATE_BYTES / 1024
            )));
        }
        let normalised: Value = serde_json::from_str(&json)
            .map_err(|_| Error::bad_request("state must be JSON-serialisable"))?;
        Ok(Self(normalised))
    }

    /// Borrow the underlying JSON value.
    #[must_use]
    pub fn as_value(&self) -> &Value {
        &self.0
    }

    /// Consume into the underlying JSON `Value`.
    #[must_use]
    pub fn into_inner(self) -> Value {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AppStateValue, MAX_STATE_BYTES};

    #[test]
    fn accepts_normal_state_and_rejects_oversized_state() {
        let ok = AppStateValue::parse(&json!({"ok": true})).unwrap();
        assert_eq!(ok.into_inner(), json!({"ok": true}));

        let big = "x".repeat(MAX_STATE_BYTES + 1);
        assert!(AppStateValue::parse(&json!({"blob": big})).is_err());
    }
}
