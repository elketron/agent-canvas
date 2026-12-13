//! `POST /api/canvases/:id/uml/classes` & `DELETE /api/canvases/:id/uml/classes/:ref`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlClass;
use serde::Serialize;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `POST /api/canvases/:id/uml/classes`.
#[derive(Debug, Serialize)]
pub struct DefineResponse {
    #[serde(flatten)]
    pub cls: UmlClass,
    pub created: bool,
    pub rejected: Vec<String>,
}

/// Endpoint: `POST /api/canvases/:id/uml/classes`.
pub async fn define(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<DefineResponse>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, cls, created, rejected) = state.store.write().await.uml_define_class(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((
        status,
        Json(DefineResponse {
            cls,
            created,
            rejected,
        }),
    ))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/classes/:ref`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "class", ref_id).await
}
