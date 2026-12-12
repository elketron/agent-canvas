//! `GET /api/canvases/:id/uml/code` — generate TypeScript or Python code from the UML model.

use axum::Json;
use axum::extract::{Path, Query, State};
use canvas_core::{UmlLanguage, generate_code};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::state::CanvasAppState;

/// Query parameters for `GET /api/canvases/:id/uml/code`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub lang: Option<String>,
}

/// Response body for `GET /api/canvases/:id/uml/code`.
#[derive(Debug, Serialize)]
pub struct Response {
    pub language: &'static str,
    pub code: String,
}

/// Endpoint: `GET /api/canvases/:id/uml/code`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
    Path(id): Path<String>,
    Query(q): Query<Request>,
) -> ApiResult<Json<Response>> {
    let lang = if q.lang.as_deref() == Some("python") {
        UmlLanguage::Python
    } else {
        UmlLanguage::Typescript
    };
    let model = state.store.write().await.get_uml(&id)?;
    let code = generate_code(&model, lang);
    Ok(Json(Response {
        language: lang.as_str(),
        code,
    }))
}
