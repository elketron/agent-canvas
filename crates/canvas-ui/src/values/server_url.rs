//! Validated HTTP/WebSocket base URL for talking to `canvas-server`.

use std::fmt;

/// Normalized server base URL without a trailing slash (e.g. `http://127.0.0.1:4477`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerUrl(String);

impl ServerUrl {
    /// Parse and normalize a server URL.
    ///
    /// # Errors
    ///
    /// Returns an error if the URL is empty or lacks an `http://` or `https://` scheme.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return Err("server URL must not be empty".to_owned());
        }
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return Err(format!(
                "server URL \"{trimmed}\" must start with http:// or https://"
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// HTTP base URL string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Build a full HTTP URL for an API path (e.g. `/api/canvases`).
    #[must_use]
    pub fn http_url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{path}", self.0)
        } else {
            format!("{}/{path}", self.0)
        }
    }

    /// Build the WebSocket URL for `/api/ws`.
    #[must_use]
    pub fn ws_url(&self) -> String {
        if let Some(rest) = self.0.strip_prefix("https://") {
            format!("wss://{rest}/api/ws")
        } else if let Some(rest) = self.0.strip_prefix("http://") {
            format!("ws://{rest}/api/ws")
        } else {
            format!("{}/api/ws", self.0)
        }
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::ServerUrl;

    #[test]
    fn normalizes_trailing_slash_and_builds_ws_url() {
        let url = ServerUrl::parse("http://127.0.0.1:4477/").unwrap();
        assert_eq!(url.as_str(), "http://127.0.0.1:4477");
        assert_eq!(url.ws_url(), "ws://127.0.0.1:4477/api/ws");
        assert_eq!(url.http_url("/api/boards"), "http://127.0.0.1:4477/api/boards");
    }

    #[test]
    fn rejects_invalid_scheme() {
        assert!(ServerUrl::parse("ftp://localhost:4477").is_err());
        assert!(ServerUrl::parse("   ").is_err());
    }
}
