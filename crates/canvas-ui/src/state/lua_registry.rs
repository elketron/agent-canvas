//! Registry of per-node [`aether_lua_ui::LuaBoard`] VMs for `NodeKind::Ui` boards.

use std::collections::{BTreeMap, HashMap};

use aether_components::Theme;
use aether_lua_ui::{LuaBoard, LuaHostAction, LuaNodeMeta, SharedSnapshot};
use canvas_core::{Canvas, Node, NodeKind};
use serde_json::{Map, Value};

/// Holds one sandboxed Lua 5.4 VM per interactive UI node on the current canvas.
#[derive(Debug, Default)]
pub struct LuaRegistry {
    boards: HashMap<String, LuaBoard>,
}

impl LuaRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all VMs when switching canvases.
    pub fn clear(&mut self) {
        self.boards.clear();
    }

    /// Reconcile VMs against the current [`Canvas`] (creating new VMs, updating scripts/titles,
    /// syncing shared state, and dropping deleted nodes).
    pub fn sync_canvas(&mut self, canvas: &Canvas, theme: &Theme) {
        let shared_map: BTreeMap<String, Value> = canvas
            .shared
            .as_ref()
            .map_or_default(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        let snapshot = SharedSnapshot {
            rev: canvas.shared_rev.unwrap_or(0),
            values: shared_map,
        };

        let mut active_ids = Vec::with_capacity(canvas.nodes.len());
        for node in &canvas.nodes {
            if node.kind != NodeKind::Ui {
                continue;
            }
            active_ids.push(node.id.as_str());
            if let Some(board) = self.boards.get_mut(&node.id) {
                board.set_script(&node.content, node.rev, theme);
                board.set_title(&node.title);
                board.set_shared_snapshot(snapshot.clone());
                if let Some(st) = &node.state {
                    board.sync_state(st.clone());
                }
            } else if let Ok(board) = LuaBoard::new(
                LuaNodeMeta {
                    id: node.id.clone(),
                    title: node.title.clone(),
                },
                &node.content,
                node.rev,
                node.state.clone().unwrap_or_else(|| Value::Object(Map::new())),
                snapshot.clone(),
            ) {
                self.boards.insert(node.id.clone(), board);
            }
        }

        self.boards
            .retain(|id, _| active_ids.iter().any(|x| *x == id));
    }

    /// Push a `UiState` server event to the matching board.
    pub fn sync_node_state(&mut self, node_id: &str, state: Value) {
        if let Some(board) = self.boards.get_mut(node_id) {
            board.sync_state(state);
        }
    }

    /// Push a `UiShared` delta to every active board on the canvas.
    pub fn sync_shared_delta(
        &mut self,
        rev: u64,
        values: &Map<String, Value>,
        deleted: &[String],
    ) {
        let map: BTreeMap<String, Value> =
            values.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for board in self.boards.values_mut() {
            board.sync_shared(rev, &map, deleted);
        }
    }

    /// Render a `NodeKind::Ui` board into `ui` and return emitted [`LuaHostAction`]s.
    pub fn render_node(
        &mut self,
        node: &Node,
        shared_rev: u64,
        shared: &Map<String, Value>,
        ui: &mut egui::Ui,
        theme: &Theme,
    ) -> Vec<LuaHostAction> {
        if !self.boards.contains_key(&node.id) {
            let shared_map: BTreeMap<String, Value> =
                shared.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            if let Ok(board) = LuaBoard::new(
                LuaNodeMeta {
                    id: node.id.clone(),
                    title: node.title.clone(),
                },
                &node.content,
                node.rev,
                node.state.clone().unwrap_or_else(|| Value::Object(Map::new())),
                SharedSnapshot {
                    rev: shared_rev,
                    values: shared_map,
                },
            ) {
                self.boards.insert(node.id.clone(), board);
            }
        }
        if let Some(board) = self.boards.get_mut(&node.id) {
            board.render(ui, theme)
        } else {
            Vec::new()
        }
    }
}
