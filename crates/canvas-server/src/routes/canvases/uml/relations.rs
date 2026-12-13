//! `POST /api/canvases/:id/uml/relations` & `DELETE /api/canvases/:id/uml/relations/:id`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use canvas_core::model::UmlRelation;
use serde::Serialize;
use serde_json::{Map, Value};

use super::{RemoveResponse, remove_kind};
use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Response body for `POST /api/canvases/:id/uml/relations`.
#[derive(Debug, Serialize)]
pub struct RelateResponse {
    #[serde(flatten)]
    pub relation: UmlRelation,
    pub created: bool,
}

/// Endpoint: `POST /api/canvases/:id/uml/relations`.
pub async fn relate(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<RelateResponse>)> {
    let input: Value = if body.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| Value::Object(Map::new()))
    };
    let (_, relation, created) = state.store.write().await.uml_relate(&id, &input)?;
    state.emit_canvas_event(&id, "updated", None, None).await;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(RelateResponse { relation, created })))
}

/// Endpoint: `DELETE /api/canvases/:id/uml/relations/:id`.
pub async fn remove(
    State(state): State<CanvasAppState>,
    Path((id, ref_id)): Path<(String, String)>,
) -> ApiResult<Json<RemoveResponse>> {
    remove_kind(state, id, "relation", ref_id).await
}
