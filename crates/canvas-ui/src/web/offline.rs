//! Network-free host for exported Lua workspaces. Reuse the editor's dock, Lua
//! registry, and action dispatch, but persist only runtime state and layout.
use aether_components::{Theme, Tone};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use canvas_core::{Canvas, CanvasMode};
use serde_json::json;
use std::collections::HashMap;
use tokio::sync::mpsc::UnboundedReceiver;
use wasm_bindgen::prelude::*;

use crate::{BackendClient, CanvasAppView, client::BackendCommand, state::to_dock_tree};

#[wasm_bindgen]
pub struct Workspace(eframe::WebRunner);

impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workspace").finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl Workspace {
    pub fn close(&self) {
        self.0.destroy();
    }
}

#[derive(serde::Deserialize)]
struct Snapshot {
    canvas: Canvas,
    images: HashMap<String, String>,
}

struct OfflineApp {
    view: CanvasAppView,
    commands: UnboundedReceiver<BackendCommand>,
    images: HashMap<String, String>,
    save: js_sys::Function,
    open: js_sys::Function,
}

#[wasm_bindgen]
pub async fn open_workspace(
    element: web_sys::HtmlCanvasElement,
    data: &str,
    save: js_sys::Function,
    open: js_sys::Function,
) -> Result<Workspace, JsValue> {
    let Snapshot { canvas, images } = serde_json::from_str(data).map_err(|e| e.to_string())?;
    let (client, commands) = BackendClient::offline();
    let mut view =
        CanvasAppView::with_client(client, canvas.id.clone(), String::new(), String::new());
    view.mode = CanvasMode::Ui;
    view.dock_tree = to_dock_tree(canvas.layout.as_ref(), &canvas.nodes);
    view.lua_registry.sync_canvas(&canvas, &view.theme);
    view.canvas = Some(canvas);
    let runner = eframe::WebRunner::new();
    runner
        .start(
            element,
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                Theme::noema().apply(&cc.egui_ctx);
                Ok(Box::new(OfflineApp {
                    view,
                    commands,
                    images,
                    save,
                    open,
                }))
            }),
        )
        .await?;
    Ok(Workspace(runner))
}

impl eframe::App for OfflineApp {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let now = ui.input(|i| i.time);
        let view = &mut self.view;
        egui::CentralPanel::default().show(ui, |ui| {
            view.ui_rect = ui.available_rect_before_wrap();
            view.render_ui_dock_workspace(ui, now);
        });
        let mut dirty = false;
        while let Ok(command) = self.commands.try_recv() {
            match command {
                BackendCommand::SetNodeState { .. }
                | BackendCommand::PatchShared { .. }
                | BackendCommand::PatchCanvas { .. }
                | BackendCommand::PatchNode { .. } => {
                    dirty = true;
                }
                BackendCommand::FetchTexture {
                    node_id,
                    request_id,
                } => {
                    let image = self
                        .images
                        .get(&node_id)
                        .and_then(|b64| STANDARD.decode(b64).ok())
                        .and_then(|bytes| image::load_from_memory(&bytes).ok())
                        .map(|img| {
                            let rgba = img.into_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            )
                        });
                    view.textures
                        .finish_request(ui.ctx(), &node_id, request_id, image, None);
                    ui.ctx().request_repaint();
                }
                BackendCommand::LoadCanvas { id, .. } => {
                    let _ = self.open.call1(&JsValue::NULL, &id.into());
                }
                BackendCommand::EmitUiEvent { .. } => {
                    view.toasts.push(
                        now,
                        "Offline copy: event not sent to an agent.",
                        Tone::Info,
                        None,
                    );
                }
                _ => {}
            }
        }
        if dirty && let Some(canvas) = &view.canvas {
            let nodes: Vec<_> = canvas
                .nodes
                .iter()
                .map(|n| {
                    json!({
                        "id": n.id, "state": n.state, "title": n.title,
                    })
                })
                .collect();
            let state = json!({
                "nodes": nodes, "shared": canvas.shared, "sharedRev": canvas.shared_rev,
                "layout": canvas.layout,
            });
            let _ = self.save.call1(&JsValue::NULL, &state.to_string().into());
            ui.ctx().request_repaint();
        }
        let _ = view.toasts.show(ui.ctx(), &view.theme);
    }
}
