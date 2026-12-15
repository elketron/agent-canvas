//! Native egui + Lua frontend for `agent-canvas` built on `aether-components` and `aether-lua-ui`.

pub mod app_view;
pub mod client;
pub mod state;
pub mod values;
pub mod views;
#[cfg(target_arch = "wasm32")]
mod web;

pub use app_view::CanvasAppView;
pub use client::{BackendClient, ClientConfig};
pub use values::{HexColor, ServerUrl};

#[cfg(test)]
mod drawing_test;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use aether_lua_ui::{LuaBoard, LuaNodeMeta, SharedSnapshot};

    #[test]
    fn demo_lua_boards_render_without_errors() {
        let demos = [
            (
                "plan-builder",
                include_str!("../../../scripts/demo-uis/plan-builder.lua"),
            ),
            (
                "approval-gate",
                include_str!("../../../scripts/demo-uis/approval-gate.lua"),
            ),
            (
                "state-inspector",
                include_str!("../../../scripts/demo-uis/state-inspector.lua"),
            ),
            (
                "json-tool",
                include_str!("../../../scripts/demo-uis/json-tool.lua"),
            ),
            (
                "incident-report",
                include_str!("../../../scripts/demo-uis/incident-report.lua"),
            ),
            (
                "mockup-control",
                include_str!("../../../scripts/demo-uis/mockup-control.lua"),
            ),
            (
                "settings-live",
                include_str!("../../../scripts/demo-uis/settings-live.lua"),
            ),
        ];
        let ctx = egui::Context::default();
        let theme = aether_components::Theme::noema();
        for (name, script) in demos {
            let mut board = LuaBoard::new(
                LuaNodeMeta {
                    id: format!("demo-{name}"),
                    title: name.to_owned(),
                },
                script,
                1,
                json!({}),
                SharedSnapshot::default(),
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                board.render(ui, &theme);
            });
            out.textures_delta.clear();
            assert!(board.last_error().is_none(), "{name}: {:?}", board.last_error());
        }
    }

    use aether_components::{AppView, Theme};
    use canvas_core::CanvasMode;
    use canvas_server::{CanvasAppState, ServerConfig, build_router};
    use serde_json::json;

    use super::{CanvasAppView, ClientConfig, ServerUrl};

    #[test]
    #[allow(clippy::too_many_lines)]
    fn end_to_end_canvas_ui_renders_all_modes_and_lua_boards_against_live_server() {
        let tmp = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();

        let (base_url, ui_canvas_id, uml_canvas_id) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");

            let state = CanvasAppState::open(ServerConfig {
                data_dir: tmp.path().join("canvases"),
                events_file: tmp.path().join("ui-events.json"),
                cache_dir: tmp.path().join("cache"),
                root_dir: tmp.path().to_path_buf(),
                base_url: base.clone(),
            })
            .unwrap();
            let router = build_router(state);
            tokio::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });

            let http = reqwest::Client::new();
            let created_ui: serde_json::Value = http
                .post(format!("{base}/api/canvases"))
                .json(&json!({ "name": "UI Smoke", "mode": "ui" }))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let ui_cid = created_ui["id"].as_str().unwrap().to_owned();

            let lua_script = r#"
                function render(ui, canvas)
                  local st = canvas.state.get()
                  ui.column(function()
                    ui.heading("Release Gate")
                    ui.kv("env", canvas.shared.get("env") or "staging")
                  end)
                  if not st.initialized then
                    canvas.state.update({ initialized = true })
                    canvas.shared.set("env", "prod")
                    canvas.emit("boot", { ok = true })
                  end
                end
            "#;
            http.post(format!("{base}/api/canvases/{ui_cid}/nodes"))
                .json(&json!({
                    "type": "ui",
                    "title": "Gate",
                    "content": lua_script,
                }))
                .send()
                .await
                .unwrap();

            let created_uml: serde_json::Value = http
                .post(format!("{base}/api/canvases"))
                .json(&json!({ "name": "UML Smoke", "mode": "uml", "session": "ses_test" }))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let uml_cid = created_uml["id"].as_str().unwrap().to_owned();
            http.post(format!("{base}/api/canvases/{uml_cid}/uml/classes"))
                .json(&json!({ "name": "Order", "attributes": ["id: string"] }))
                .send()
                .await
                .unwrap();

            (base, ui_cid, uml_cid)
        });

        let mut view = CanvasAppView::start(ClientConfig {
            server_url: ServerUrl::parse(&base_url).unwrap(),
            auto_start: false,
            root_dir: tmp.path().to_path_buf(),
            initial_canvas: Some(ui_canvas_id.clone()),
            initial_session: None,
        })
        .unwrap();

        let ctx = egui::Context::default();
        Theme::noema().apply(&ctx);

        for _ in 0..25 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                view.ui(ui);
            });
            out.textures_delta.clear();
            if view.canvas.as_ref().is_some_and(|c| c.id == ui_canvas_id)
                && view.canvases.iter().any(|c| c.id == uml_canvas_id)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(view.mode, CanvasMode::Ui);
        assert!(view.canvases.iter().any(|c| c.id == uml_canvas_id));

        // Give the background HTTP worker a moment to persist Lua's state/shared/emit actions.
        std::thread::sleep(Duration::from_millis(120));
        let (events, shared) = rt.block_on(async {
            let http = reqwest::Client::new();
            let ev: Vec<serde_json::Value> = http
                .get(format!("{base_url}/api/ui-events?canvas={ui_canvas_id}"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let sh: serde_json::Value = http
                .get(format!("{base_url}/api/canvases/{ui_canvas_id}/shared"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            (ev, sh)
        });
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], "boot");
        assert_eq!(shared["values"]["env"], "prod");

        // Switch to UML canvas and render a frame
        view.load_canvas(&uml_canvas_id, None, false, false, None);
        for _ in 0..25 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                view.ui(ui);
            });
            out.textures_delta.clear();
            if view.canvas.as_ref().is_some_and(|c| c.id == uml_canvas_id) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(view.mode, CanvasMode::Uml);
        assert_eq!(view.session, "ses_test");
        assert_eq!(view.browse_scope, "*");
        assert!(view.title().contains("UML Smoke"));
    }
}
