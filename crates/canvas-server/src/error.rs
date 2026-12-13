//! HTTP error representation for `canvas-server`.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use canvas_core::Error as CoreError;
use serde_json::json;

/// HTTP status + JSON error message returned by endpoint handlers.
#[derive(Debug)]
pub struct ApiError {
    /// HTTP status code.
    pub status: StatusCode,
    /// Error message serialized as `{ "error": ... }`.
    pub message: String,
}

impl ApiError {
    /// Construct a 400 Bad Request error.
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }

    /// Construct a 404 Not Found error.
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
}

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        let status = StatusCode::from_u16(err.status_code())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        Self {
            status,
            message: err.to_string(),
        }
    }
}

impl From<canvas_render::Error> for ApiError {
    fn from(err: canvas_render::Error) -> Self {
        let status = match err {
            canvas_render::Error::UnsupportedNodeKind => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            message: err.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, axum::Json(json!({ "error": self.message }))).into_response()
    }
}

/// Convenience result alias for endpoint handlers.
pub type ApiResult<T> = std::result::Result<T, ApiError>;
