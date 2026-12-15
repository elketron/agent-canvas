//! HTTP, SSE, and WebSocket backend server for `agent-canvas`.
//!
//! Serves the REST API (`/api/*`), live SSE (`/api/events`) and WebSocket (`/api/ws`) event
//! streams, `.acanvas` bundle import/export, UML codegen, and background 2× DPR PNG snapshot
//! rendering for HTML+CSS and Mermaid boards.

pub mod bundle_path;
pub mod error;
pub mod events;
pub mod resolved_path;
pub(crate) mod routes;
pub mod state;

use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde_json::{Value, json};

pub use bundle_path::BundlePath;
pub use error::{ApiError, ApiResult};
pub use events::ServerEvent;
pub use resolved_path::ResolvedPath;
pub use state::{CanvasAppState, ServerConfig};

async fn api_not_found() -> ApiError {
    ApiError::not_found("not found")
}

async fn root_status() -> Json<Value> {
    Json(json!({
        "service": "agent-canvas",
        "status": "ok",
        "api": "/api/canvases",
        "viewer": "Run `canvas-ui` to open the native viewer."
    }))
}

/// Build the complete Axum router for `agent-canvas`.
#[allow(clippy::too_many_lines)]
pub fn build_router(state: CanvasAppState) -> Router {
    let api = Router::new()
        .route("/events", get(routes::sse_events::endpoint))
        .route("/ws", get(routes::ws_events::endpoint))
        .route("/boards", get(routes::boards::endpoint))
        .route("/sessions", get(routes::sessions::endpoint))
        .route("/screenshot", post(routes::screenshot::endpoint))
        .route("/annotations", get(routes::annotations::list::endpoint))
        .route(
            "/annotations/resolve",
            post(routes::annotations::resolve::endpoint),
        )
        .route(
            "/annotations/{id}",
            patch(routes::annotations::update::endpoint)
                .delete(routes::annotations::delete::endpoint),
        )
        .route("/folders/save", post(routes::folders::save::endpoint))
        .route("/folders/load", post(routes::folders::load::endpoint))
        .route("/bundles/import", post(routes::bundles::import::endpoint))
        .route("/bundles/save", post(routes::bundles::save::endpoint))
        .route("/bundles/load", post(routes::bundles::load::endpoint))
        .route("/ui-events", get(routes::ui_events::endpoint))
        .route("/cache/{hash}", get(routes::cache::endpoint))
        .route(
            "/canvases",
            get(routes::canvases::list::endpoint).post(routes::canvases::create::endpoint),
        )
        .route("/canvases/default", get(routes::canvases::default::endpoint))
        .route(
            "/canvases/{id}",
            get(routes::canvases::get::endpoint)
                .patch(routes::canvases::update::endpoint)
                .delete(routes::canvases::delete::endpoint),
        )
        .route(
            "/canvases/{id}/shared",
            get(routes::canvases::shared::get)
                .patch(routes::canvases::shared::patch)
                .put(routes::canvases::shared::put),
        )
        .route(
            "/canvases/{id}/bundle",
            get(routes::canvases::bundle::endpoint),
        )
        .route(
            "/canvases/{id}/links",
            post(routes::canvases::links::link),
        )
        .route(
            "/canvases/{id}/links/{to}",
            delete(routes::canvases::links::unlink),
        )
        .route("/canvases/{id}/nodes", post(routes::canvases::nodes::endpoint))
        .route(
            "/canvases/{id}/positions",
            patch(routes::canvases::positions::endpoint),
        )
        .route("/canvases/{id}/edges", post(routes::canvases::edges::endpoint))
        .route("/canvases/{id}/focus", post(routes::canvases::focus::endpoint))
        .route("/canvases/{id}/view", post(routes::canvases::view::endpoint))
        .route(
            "/canvases/{id}/annotations",
            get(routes::canvases::annotations::list)
                .post(routes::canvases::annotations::add),
        )
        .route(
            "/canvases/{id}/annotations/send",
            post(routes::canvases::annotations::send),
        )
        .route(
            "/canvases/{id}/uml",
            get(routes::canvases::uml::model::get).put(routes::canvases::uml::model::set),
        )
        .route(
            "/canvases/{id}/uml/code",
            get(routes::canvases::uml::code::endpoint),
        )
        .route(
            "/canvases/{id}/uml/classes",
            post(routes::canvases::uml::classes::define),
        )
        .route(
            "/canvases/{id}/uml/classes/{ref_id}",
            delete(routes::canvases::uml::classes::remove),
        )
        .route(
            "/canvases/{id}/uml/relations",
            post(routes::canvases::uml::relations::relate),
        )
        .route(
            "/canvases/{id}/uml/relations/{ref_id}",
            delete(routes::canvases::uml::relations::remove),
        )
        .route(
            "/canvases/{id}/uml/states",
            post(routes::canvases::uml::states::add),
        )
        .route(
            "/canvases/{id}/uml/states/{ref_id}",
            delete(routes::canvases::uml::states::remove),
        )
        .route(
            "/canvases/{id}/uml/transitions",
            post(routes::canvases::uml::transitions::add),
        )
        .route(
            "/canvases/{id}/uml/transitions/{ref_id}",
            delete(routes::canvases::uml::transitions::remove),
        )
        .route(
            "/canvases/{id}/uml/sequences",
            post(routes::canvases::uml::sequences::add),
        )
        .route(
            "/canvases/{id}/uml/sequences/{ref_id}",
            delete(routes::canvases::uml::sequences::remove),
        )
        .route(
            "/canvases/{id}/uml/sequences/{seq}/messages",
            post(routes::canvases::uml::messages::add),
        )
        .route(
            "/canvases/{id}/uml/sequences/{seq}/fragments",
            post(routes::canvases::uml::fragments::add),
        )
        .route(
            "/canvases/{id}/uml/messages/{ref_id}",
            delete(routes::canvases::uml::messages::remove),
        )
        .route(
            "/canvases/{id}/uml/fragments/{ref_id}",
            delete(routes::canvases::uml::fragments::remove),
        )
        .route(
            "/canvases/{id}/uml/positions",
            patch(routes::canvases::uml::positions::endpoint),
        )
        .route("/nodes/{id}/restore", post(routes::nodes::restore::endpoint))
        .route("/nodes/{id}/render", get(routes::nodes::render::endpoint))
        .route("/nodes/{id}/app", get(routes::nodes::render::endpoint))
        .route(
            "/nodes/{id}/texture.png",
            get(routes::nodes::texture::endpoint),
        )
        .route(
            "/nodes/{id}/state",
            get(routes::nodes::state::get)
                .put(routes::nodes::state::set)
                .patch(routes::nodes::state::set),
        )
        .route(
            "/nodes/{id}/events",
            get(routes::nodes::events::list).post(routes::nodes::events::record),
        )
        .route(
            "/nodes/{id}",
            get(routes::nodes::get::endpoint)
                .patch(routes::nodes::update::endpoint)
                .delete(routes::nodes::delete::endpoint),
        )
        .route("/edges/{id}", delete(routes::edges::delete::endpoint))
        .fallback(api_not_found);

    let router = Router::new().nest("/api", api).with_state(state);
    let web = std::env::var_os("CANVAS_WEB_DIR").map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok().map(|exe| exe.with_file_name("web")));
    if let Some(dir) = web.filter(|dir| dir.join("index.html").is_file()) {
        browser_routes(router, &dir)
    } else {
        router.route("/", get(root_status))
    }
}

// Only serve the packaged frontend, never the working directory or canvas files.
fn browser_routes(mut router: Router, dir: &std::path::Path) -> Router {
    use axum::http::{StatusCode, header};
    for (route, name, mime) in [
        ("/", "index.html", "text/html; charset=utf-8"),
        ("/canvas_ui.js", "canvas_ui.js", "text/javascript"),
        ("/wasi.js", "wasi.js", "text/javascript"),
        ("/canvas_ui_bg.wasm", "canvas_ui_bg.wasm", "application/wasm"),
    ] {
        let path = dir.join(name);
        router = router.route(route, get(move || async move {
            let bytes = tokio::fs::read(path).await.map_err(|_| StatusCode::NOT_FOUND)?;
            Ok::<_, StatusCode>(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], bytes))
        }));
    }
    router
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use super::{CanvasAppState, ServerConfig, build_router};

    async fn spawn_test_server() -> (tempfile::TempDir, String) {
        let tmp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");

        let state = CanvasAppState::open(ServerConfig {
            data_dir: tmp.path().join("canvases"),
            events_file: tmp.path().join("ui-events.json"),
            cache_dir: tmp.path().join("cache"),
            root_dir: tmp.path().to_path_buf(),
            base_url: base_url.clone(),
        })
        .unwrap();

        let router = build_router(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        (tmp, base_url)
    }

    #[tokio::test]
    async fn full_rest_crud_shared_events_uml_and_bundles() {
        let (_tmp, base) = spawn_test_server().await;
        let client = reqwest::Client::new();

        let created: Value = client
            .post(format!("{base}/api/canvases"))
            .json(&json!({"name": "API Test", "mode": "ui", "session": "ses_1"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let cid = created["id"].as_str().unwrap().to_owned();
        assert_eq!(cid, "ses-1-api-test");

        let node: Value = client
            .post(format!("{base}/api/canvases/{cid}/nodes"))
            .json(&json!({"type": "html", "title": "Panel", "content": "<p>ok</p>"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let nid = node["id"].as_str().unwrap().to_owned();

        let ev_res = client
            .post(format!("{base}/api/nodes/{nid}/events"))
            .json(&json!({"type": "approve", "payload": {"ok": true}}))
            .send()
            .await
            .unwrap();
        assert_eq!(ev_res.status(), 201);

        let events: Vec<Value> = client
            .get(format!("{base}/api/ui-events?canvas={cid}"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], "approve");

        let shared: Value = client
            .patch(format!("{base}/api/canvases/{cid}/shared"))
            .json(&json!({"values": {"filters.env": "prod"}}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(shared["rev"], 1);
        assert_eq!(shared["values"]["filters.env"], "prod");

        let bundle_bytes = client
            .get(format!("{base}/api/canvases/{cid}/bundle"))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let imported: Value = client
            .post(format!("{base}/api/bundles/import?prefix=copy-&session=ses_2"))
            .body(bundle_bytes)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imported["imported"].as_array().unwrap().len(), 1);
        let new_cid = imported["root"].as_str().unwrap();

        let shared_copy: Value = client
            .get(format!("{base}/api/canvases/{new_cid}/shared"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(shared_copy["values"]["filters.env"], "prod");

        let uml_cls: Value = client
            .post(format!("{base}/api/canvases/{cid}/uml/classes"))
            .json(&json!({"name": "Order", "attributes": ["id: string"]}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(uml_cls["created"], true);

        let code: Value = client
            .get(format!("{base}/api/canvases/{cid}/uml/code?lang=typescript"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(code["code"].as_str().unwrap().contains("export class Order"));
    }
}
