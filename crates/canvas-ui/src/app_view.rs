//! [`CanvasAppView`] — core application state, event loop, and `aether_components::AppView` impl.

use std::collections::{HashMap, HashSet};

use aether_components::{AppView, DockTree, DockWorkspaceState, Theme, ToastStack, Tone, dock_workspace};
use aether_lua_ui::LuaHostAction;
use canvas_core::{
    Annotation, AnnotationStatus, Canvas, CanvasMode, CanvasSummary, Node, NodeKind,
};
use egui::{Pos2, Rect, Vec2};
use serde_json::json;

use crate::client::{
    BackendClient, BackendCommand, BackendUpdate, ClientConfig, WireServerEvent, layout_patch,
    url_encode,
};
use crate::state::{
    AnnTool, AnnotDraft, AnnotModal, BundlePathModal, Camera, CanvasDrag, CodeModal, EditorModal,
    LuaRegistry, NavEntry, NewCanvasModal, RelatedModal, SendAnnotsModal, SwitcherModal,
    TextureCache, TrailItem, UmlDrag, UmlSelection, UmlView, UndoHistory, UndoOp,
    dockable_items, from_dock_tree, to_dock_tree,
};
use crate::values::HexColor;

const COLLAPSED_GROUP_H: f64 = 98.0;

/// Native egui frontend for `agent-canvas` implementing [`aether_components::AppView`].
#[allow(clippy::struct_excessive_bools)]
pub struct CanvasAppView {
    pub(crate) theme: Theme,
    pub(crate) client: BackendClient,
    pub(crate) boot_id: Option<String>,
    pub(crate) live: bool,
    pub(crate) session: String,
    pub(crate) browse_scope: String,
    pub(crate) canvas_id: String,
    pub(crate) canvas: Option<Canvas>,
    pub(crate) canvases: Vec<CanvasSummary>,
    pub(crate) boards: Vec<canvas_core::BoardEntry>,
    pub(crate) mode: CanvasMode,
    pub(crate) camera: Camera,
    pub(crate) textures: TextureCache,
    dock_image_views: HashMap<String, aether_components::ImageViewportState>,
    pub(crate) markdown_cache: HashMap<
        String,
        (u64, u32, u32, aether_components::markdown::Markdown),
    >,
    pub(crate) lua_registry: LuaRegistry,
    pub(crate) history: UndoHistory,
    pub(crate) toasts: ToastStack,
    pub(crate) selected_node: Option<String>,
    pub(crate) focused_board: Option<String>,
    pub(crate) pre_focus_view: Option<(f32, f32, f32)>,
    pub(crate) linking: bool,
    pub(crate) drawing_boxes: bool,
    pub(crate) box_start: Option<Pos2>,
    zoom_start: Option<Pos2>,
    pub(crate) link_from: Option<String>,
    pub(crate) flow_id: Option<String>,
    pub(crate) flow_step: usize,
    pub(crate) trail: Vec<TrailItem>,
    pub(crate) nav: Vec<NavEntry>,
    pub(crate) nav_index: usize,
    pub(crate) dock_tree: DockTree,
    pub(crate) dock_ws: DockWorkspaceState,
    pub(crate) annotating: bool,
    pub(crate) ann_tool: AnnTool,
    pub(crate) ann_color: String,
    pub(crate) ann_draft: Option<AnnotDraft>,
    pub(crate) uml_view: UmlView,
    pub(crate) uml_sel: Option<UmlSelection>,
    pub(crate) uml_drag: Option<UmlDrag>,
    pub(crate) drag: Option<CanvasDrag>,
    pub(crate) flash_nodes: HashSet<String>,
    pub(crate) minimap_open: bool,
    pub(crate) last_reported_focus: Option<(String, Option<String>)>,
    pub(crate) saved_views: HashMap<String, (f32, f32, f32)>,
    pub(crate) editor_modal: Option<EditorModal>,
    pub(crate) annot_modal: Option<AnnotModal>,
    pub(crate) send_annots_modal: Option<SendAnnotsModal>,
    pub(crate) new_canvas_modal: Option<NewCanvasModal>,
    pub(crate) related_modal: Option<RelatedModal>,
    pub(crate) switcher_modal: Option<SwitcherModal>,
    pub(crate) code_modal: Option<CodeModal>,
    pub(crate) bundle_modal: Option<BundlePathModal>,
    pub(crate) confirm_delete_node: Option<String>,
    pub(crate) confirm_delete_canvas: bool,
    pub(crate) pending_fit_on_load: bool,
    pub(crate) view_title: String,
    pub(crate) ui_rect: Rect,
}

impl std::fmt::Debug for CanvasAppView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasAppView")
            .field("canvas_id", &self.canvas_id)
            .field("session", &self.session)
            .field("mode", &self.mode)
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
}

impl CanvasAppView {
    /// Start the background network worker and initialize a [`CanvasAppView`].
    ///
    /// # Errors
    ///
    /// Returns an error if the Tokio background worker cannot be spawned.
    pub fn start(config: ClientConfig) -> anyhow::Result<Self> {
        let initial_session = config.initial_session.clone().unwrap_or_default();
        let browse_scope = config.browse_scope();
        let initial_canvas = config
            .initial_canvas
            .clone()
            .unwrap_or_else(|| "main".to_owned());
        let client = BackendClient::start(config)?;
        Ok(Self::with_client(client, initial_canvas, initial_session, browse_scope))
    }

    pub(crate) fn with_client(
        client: BackendClient, initial_canvas: String, initial_session: String, browse_scope: String,
    ) -> Self {
        Self {
            theme: Theme::noema(),
            client,
            boot_id: None,
            live: false,
            session: initial_session,
            browse_scope,
            canvas_id: initial_canvas,
            canvas: None,
            canvases: Vec::new(),
            boards: Vec::new(),
            mode: CanvasMode::Board,
            camera: Camera::default(),
            textures: TextureCache::new(),
            dock_image_views: HashMap::new(),
            markdown_cache: HashMap::new(),
            lua_registry: LuaRegistry::new(),
            history: UndoHistory::new(),
            toasts: ToastStack::new(),
            selected_node: None,
            focused_board: None,
            pre_focus_view: None,
            linking: false,
            drawing_boxes: false,
            box_start: None,
            zoom_start: None,
            link_from: None,
            flow_id: None,
            flow_step: 0,
            trail: Vec::new(),
            nav: Vec::new(),
            nav_index: 0,
            dock_tree: DockTree::default(),
            dock_ws: DockWorkspaceState::default(),
            annotating: false,
            ann_tool: AnnTool::Pin,
            ann_color: "#e05a5a".to_owned(),
            ann_draft: None,
            uml_view: UmlView::Classes,
            uml_sel: None,
            uml_drag: None,
            drag: None,
            flash_nodes: HashSet::new(),
            minimap_open: true,
            last_reported_focus: None,
            saved_views: HashMap::new(),
            editor_modal: None,
            annot_modal: None,
            send_annots_modal: None,
            new_canvas_modal: None,
            related_modal: None,
            switcher_modal: None,
            code_modal: None,
            bundle_modal: None,
            confirm_delete_node: None,
            confirm_delete_canvas: false,
            pending_fit_on_load: true,
            view_title: "Agent Canvas".to_owned(),
            ui_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0)),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn process_backend_updates(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let updates = self.client.drain_updates();
        for upd in updates {
            match upd {
                BackendUpdate::Connection { live, boot_id } => {
                    self.live = live;
                    if let Some(bid) = boot_id {
                        if let Some(prev) = &self.boot_id
                            && *prev != bid
                            && !self.canvas_id.is_empty()
                        {
                            self.textures.clear();
                            self.client.send(BackendCommand::LoadCanvas {
                                id: self.canvas_id.clone(),
                                focus_node: None,
                            });
                            self.client.send(BackendCommand::ListCanvases {
                                session: self.browse_scope.clone(),
                            });
                        }
                        self.boot_id = Some(bid);
                    }
                }
                BackendUpdate::Canvases(list) => {
                    self.canvases = list;
                }
                BackendUpdate::CanvasLoaded { canvas, focus_node } => {
                    self.apply_loaded_canvas(ctx, *canvas, focus_node);
                }
                BackendUpdate::CanvasCreated(canvas) => {
                    let cid = canvas.id.clone();
                    self.load_canvas(&cid, None, false, false, None);
                    self.client.send(BackendCommand::ListCanvases {
                        session: self.browse_scope.clone(),
                    });
                }
                BackendUpdate::CanvasDeleted(deleted_id) => {
                    if self.canvas_id == deleted_id {
                        self.client.send(BackendCommand::OpenDefaultCanvas {
                            session: self.session.clone(),
                        });
                    }
                    self.client.send(BackendCommand::ListCanvases {
                        session: self.browse_scope.clone(),
                    });
                }
                BackendUpdate::CanvasLinksUpdated { canvas_id, links } => {
                    if let Some(c) = &mut self.canvas
                        && c.id == canvas_id
                    {
                        c.links = Some(links.clone());
                    }
                    if let Some(entry) = self.canvases.iter_mut().find(|c| c.id == canvas_id) {
                        entry.links = links;
                    }
                }
                BackendUpdate::BoardsLoaded(boards) => {
                    self.boards = boards;
                    if let Some(sw) = &mut self.switcher_modal {
                        sw.loading = false;
                    }
                }
                BackendUpdate::NodeCreated { canvas_id, node } => {
                    if self.canvas_id == canvas_id {
                        let nid = node.id.clone();
                        let should_focus = node.author == canvas_core::Author::User;
                        if let Some(c) = &mut self.canvas
                            && !c.nodes.iter().any(|n| n.id == nid)
                        {
                            c.nodes.push(*node);
                        }
                        if let Some(c) = &self.canvas {
                            self.lua_registry.sync_canvas(c, &self.theme);
                            if self.mode == CanvasMode::Ui {
                                self.dock_tree = to_dock_tree(c.layout.as_ref(), &c.nodes);
                            }
                        }
                        if should_focus {
                            self.flash_nodes.insert(nid.clone());
                            self.selected_node = Some(nid.clone());
                            self.open_editor(&nid);
                        }
                    }
                }
                BackendUpdate::EdgeCreated { canvas_id, edge } => {
                    if self.canvas_id == canvas_id
                        && let Some(c) = &mut self.canvas
                        && !c.edges.iter().any(|e| e.id == edge.id)
                    {
                        c.edges.push(edge);
                    }
                }
                BackendUpdate::AnnotationCreated {
                    canvas_id,
                    annotation,
                    open_editor_after,
                } => {
                    if self.canvas_id == canvas_id
                        && let Some(c) = &mut self.canvas
                    {
                        let aid = annotation.id.clone();
                        let anns = c.annotations.get_or_insert_with(Vec::new);
                        if !anns.iter().any(|a| a.id == aid) {
                            anns.push(annotation);
                        }
                        if open_editor_after {
                            self.open_annot_modal(&aid);
                        }
                    }
                }
                BackendUpdate::AnnotationUpdated(annotation) => {
                    if let Some(c) = &mut self.canvas
                        && let Some(anns) = &mut c.annotations
                        && let Some(slot) = anns.iter_mut().find(|a| a.id == annotation.id)
                    {
                        *slot = annotation;
                    }
                }
                BackendUpdate::AnnotationsSent { sent_ids } => {
                    if let Some(c) = &mut self.canvas
                        && let Some(anns) = &mut c.annotations
                    {
                        for ann in anns {
                            if sent_ids.iter().any(|id| id == &ann.id) {
                                ann.status = AnnotationStatus::Sent;
                            }
                        }
                    }
                }
                BackendUpdate::UmlCode { language, code } => {
                    let cname = self
                        .canvas
                        .as_ref()
                        .map_or_else(String::new, |c| c.name.clone());
                    let lang_key = if language == "python" {
                        "python"
                    } else {
                        "typescript"
                    }
                    .to_owned();
                    self.code_modal = Some(CodeModal {
                        lang: lang_key,
                        code,
                        meta: format!("{cname} · {language}"),
                    });
                }
                BackendUpdate::TextureLoaded {
                    node_id,
                    request_id,
                    image,
                    hash,
                } => {
                    self.textures.finish_request(ctx, &node_id, request_id, image, hash);
                }
                BackendUpdate::WsEvent(ev) => self.handle_ws_event(now, ev),
                BackendUpdate::Toast { message, is_error } => {
                    self.toasts.push(
                        now,
                        message,
                        if is_error { Tone::Err } else { Tone::Info },
                        None,
                    );
                }
            }
        }
    }

    fn apply_loaded_canvas(
        &mut self,
        ctx: &egui::Context,
        canvas: Canvas,
        focus_node: Option<String>,
    ) {
        let same_canvas = self.canvas.as_ref().is_some_and(|c| c.id == canvas.id);
        if !same_canvas {
            self.textures.trim();
            self.dock_image_views.clear();
            self.dock_ws = DockWorkspaceState::default();
            self.markdown_cache.clear();
            self.lua_registry.clear();
            self.selected_node = None;
            self.focused_board = None;
            self.pre_focus_view = None;
            self.flow_id = None;
            self.flow_step = 0;
            self.uml_view = UmlView::Classes;
            self.uml_sel = None;
            self.set_linking(false);
        }

        self.canvas_id.clone_from(&canvas.id);
        self.session = canvas.session.clone().unwrap_or_default();
        self.mode = canvas.mode();
        self.view_title = format!("Agent Canvas — {}", canvas.name);
        self.lua_registry.sync_canvas(&canvas, &self.theme);

        if self.mode == CanvasMode::Ui {
            self.dock_tree = to_dock_tree(canvas.layout.as_ref(), &canvas.nodes);
        }

        // Preserve ongoing drag geometry when background refreshes land
        let mut next = canvas;
        if let Some(drag) = &self.drag {
            for m in &drag.initial_moves {
                if let Some(n) = next.nodes.iter_mut().find(|x| x.id == m.id) {
                    if let Some(x) = m.x {
                        n.x = x;
                    }
                    if let Some(y) = m.y {
                        n.y = y;
                    }
                    if let Some(w) = m.w {
                        n.w = w;
                    }
                    if let Some(h) = m.h {
                        n.h = h;
                    }
                }
            }
        }
        self.canvas = Some(next);

        if let Some(nid) = focus_node {
            self.focus_node(&nid, ctx.input(|i| i.time));
        } else if !same_canvas || self.pending_fit_on_load {
            self.pending_fit_on_load = false;
            if let Some(saved) = self.saved_views.get(&self.canvas_id).copied() {
                self.camera.restore(saved);
            } else {
                self.fit_all(false, ctx.input(|i| i.time));
            }
        }

        self.push_nav_if_needed();
        self.report_viewer_focus();
    }

    #[allow(clippy::too_many_lines)]
    fn handle_ws_event(&mut self, now: f64, ev: WireServerEvent) {
        match ev {
            WireServerEvent::Hello { .. }
            | WireServerEvent::UiEvent { .. }
            | WireServerEvent::Annotations { .. } => {}
            WireServerEvent::Canvases => {
                self.client.send(BackendCommand::ListCanvases {
                    session: self.browse_scope.clone(),
                });
            }
            WireServerEvent::Canvas {
                canvas_id,
                action,
                node_id,
                title,
                session,
            } => {
                if session.unwrap_or_default() != self.session {
                    return;
                }
                if canvas_id == self.canvas_id {
                    if let Some(nid) = node_id
                        && action != "deleted"
                        && self.drag.as_ref().is_none_or(|d| d.node_id != nid)
                    {
                        self.flash_nodes.insert(nid);
                    }
                    self.client.send(BackendCommand::LoadCanvas {
                        id: self.canvas_id.clone(),
                        focus_node: None,
                    });
                } else if action == "created" {
                    let ttl = title.unwrap_or_else(|| "Board".to_owned());
                    let target = match node_id {
                        Some(nid) => format!("show:{canvas_id}:{nid}"),
                        None => format!("show:{canvas_id}"),
                    };
                    self.toasts.push(
                        now,
                        format!("New “{ttl}” on canvas {canvas_id}"),
                        Tone::Accent,
                        Some(("Show".to_owned(), target)),
                    );
                }
            }
            WireServerEvent::Focus {
                canvas_id,
                node_id,
                session,
            } => {
                if session.unwrap_or_default() != self.session {
                    return;
                }
                if canvas_id != self.canvas_id {
                    self.load_canvas(&canvas_id, node_id, false, true, None);
                } else if let Some(nid) = node_id {
                    self.focus_node(&nid, now);
                } else {
                    self.fit_all(true, now);
                }
            }
            WireServerEvent::UiState {
                canvas_id,
                node_id,
                state,
            } => {
                if canvas_id == self.canvas_id {
                    if let Some(c) = &mut self.canvas
                        && let Some(n) = c.nodes.iter_mut().find(|x| x.id == node_id)
                    {
                        n.state = Some(state.clone());
                    }
                    self.lua_registry.sync_node_state(&node_id, state);
                }
            }
            WireServerEvent::UiShared {
                canvas_id,
                rev,
                values,
                deleted,
                ..
            } => {
                if canvas_id == self.canvas_id
                    && let Some(c) = &mut self.canvas
                    && rev > c.shared_rev.unwrap_or(0)
                {
                    let shared = c.shared.get_or_insert_with(serde_json::Map::new);
                    for (k, v) in &values {
                        shared.insert(k.clone(), v.clone());
                    }
                    for k in &deleted {
                        shared.remove(k);
                    }
                    c.shared_rev = Some(rev);
                    self.lua_registry.sync_shared_delta(rev, &values, &deleted);
                }
            }
            WireServerEvent::NodeTextureUpdated { node_id, rev, hash, .. } => {
                self.textures.snapshot_available(&node_id, rev, hash);
            }
        }
    }

    pub(crate) fn load_canvas(
        &mut self,
        id: &str,
        focus_node: Option<String>,
        keep_trail: bool,
        from_history: bool,
        trail_override: Option<Vec<TrailItem>>,
    ) {
        self.sync_nav_entry();
        if let Some(c) = &self.canvas {
            let v = if self.focused_board.is_some() {
                self.pre_focus_view.unwrap_or_else(|| self.camera.snapshot())
            } else {
                self.camera.snapshot()
            };
            self.saved_views.insert(c.id.clone(), v);
        }
        if let Some(tr) = trail_override {
            self.trail = tr;
        } else if !keep_trail {
            self.trail.clear();
        }
        if !from_history {
            self.pending_fit_on_load = true;
        }
        id.clone_into(&mut self.canvas_id);
        self.client.send(BackendCommand::LoadCanvas {
            id: id.to_owned(),
            focus_node,
        });
    }

    pub(crate) fn set_mode(&mut self, mode: CanvasMode, now_secs: f64) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.set_linking(false);
        self.set_annotating(false);
        if mode != CanvasMode::Diagram {
            self.flow_id = None;
            self.flow_step = 0;
        }
        if mode != CanvasMode::Board {
            self.focused_board = None;
            self.pre_focus_view = None;
        }
        if mode == CanvasMode::Ui {
            if let Some(c) = &self.canvas {
                self.dock_tree = to_dock_tree(c.layout.as_ref(), &c.nodes);
            }
        } else if let Some(saved) = self.saved_views.get(&self.canvas_id).copied() {
            self.camera.restore(saved);
        } else {
            self.fit_all(false, now_secs);
        }
        if let Some(c) = &mut self.canvas {
            c.mode = Some(mode);
            self.client.send(BackendCommand::PatchCanvas {
                canvas_id: c.id.clone(),
                patch: json!({ "mode": mode }),
            });
        }
    }

    pub(crate) fn set_linking(&mut self, on: bool) {
        self.drawing_boxes = false;
        self.box_start = None;
        self.linking = on;
        self.link_from = None;
        if on {
            self.set_annotating(false);
        }
    }

    pub(crate) fn set_annotating(&mut self, on: bool) {
        if on && self.mode == CanvasMode::Ui {
            return;
        }
        self.annotating = on;
        self.ann_draft = None;
        if on {
            self.set_linking(false);
        }
    }

    pub(crate) fn effective_rect(n: &Node) -> Rect {
        let h = if n.kind == NodeKind::Group && n.collapsed == Some(true) {
            COLLAPSED_GROUP_H
        } else {
            n.h
        };
        let w = if n.kind == NodeKind::Group && n.collapsed == Some(true) {
            n.w.min(360.0)
        } else {
            n.w
        };
        #[allow(clippy::cast_possible_truncation)]
        Rect::from_min_size(Pos2::new(n.x as f32, n.y as f32), Vec2::new(w as f32, h as f32))
    }

    pub(crate) fn is_hidden_by_collapse(&self, node_id: &str) -> bool {
        let Some(c) = &self.canvas else {
            return false;
        };
        let by_id: HashMap<&str, &Node> = c.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let mut cur = by_id.get(node_id).copied();
        let mut seen = HashSet::from([node_id]);
        while let Some(pid) = cur.and_then(|n| n.parent_id.as_deref()) {
            if !seen.insert(pid) {
                break;
            }
            let Some(parent) = by_id.get(pid).copied() else {
                break;
            };
            if parent.kind == NodeKind::Group && parent.collapsed == Some(true) {
                return true;
            }
            cur = Some(parent);
        }
        false
    }

    pub(crate) fn resolve_endpoint<'a>(node_id: &'a str, by_id: &HashMap<&'a str, &'a Node>) -> Option<&'a str> {
        let mut cur = by_id.get(node_id).copied()?;
        let mut resolved = node_id;
        let mut seen = HashSet::from([node_id]);
        while let Some(pid) = cur.parent_id.as_deref() {
            if !seen.insert(pid) {
                break;
            }
            let Some(parent) = by_id.get(pid).copied() else {
                break;
            };
            if parent.kind == NodeKind::Group && parent.collapsed == Some(true) {
                resolved = parent.id.as_str();
            }
            cur = parent;
        }
        Some(resolved)
    }

    pub(crate) fn descendants_of<'a>(&'a self, group_id: &str) -> Vec<&'a Node> {
        let Some(c) = &self.canvas else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut queue = vec![group_id];
        let mut seen = HashSet::from([group_id]);
        while let Some(pid) = queue.pop() {
            for n in &c.nodes {
                if n.parent_id.as_deref() == Some(pid) && seen.insert(n.id.as_str()) {
                    out.push(n);
                    if n.kind == NodeKind::Group {
                        queue.push(n.id.as_str());
                    }
                }
            }
        }
        out
    }

    pub(crate) fn visible_nodes(&self) -> Vec<&Node> {
        let Some(c) = &self.canvas else {
            return Vec::new();
        };
        c.nodes
            .iter()
            .filter(|n| !self.is_hidden_by_collapse(&n.id))
            .collect()
    }

    pub(crate) fn reading_order(&self) -> Vec<&Node> {
        let mut nodes = self.visible_nodes();
        nodes.sort_by(|a, b| {
            a.y.total_cmp(&b.y)
                .then_with(|| a.x.total_cmp(&b.x))
        });
        nodes
    }

    pub(crate) fn visible_canvas_rect(&self) -> Rect {
        let inspector_w = if self.inspector_open() { 382.0 } else { 0.0 };
        let top = if self.ui_rect.width() < 1300.0 {
            98.0
        } else {
            56.0
        };
        Rect::from_min_max(
            Pos2::new(self.ui_rect.left() + 16.0, self.ui_rect.top() + top),
            Pos2::new(
                (self.ui_rect.right() - inspector_w - 16.0).max(self.ui_rect.left() + 240.0),
                (self.ui_rect.bottom() - 80.0).max(self.ui_rect.top() + 200.0),
            ),
        )
    }

    pub(crate) fn inspector_open(&self) -> bool {
        match self.mode {
            CanvasMode::Diagram => self.selected_node.is_some(),
            CanvasMode::Uml => self.uml_sel.is_some(),
            CanvasMode::Board | CanvasMode::Ui => false,
        }
    }

    pub(crate) fn fit_all(&mut self, animate: bool, now_secs: f64) {
        if self.mode == CanvasMode::Ui {
            return;
        }
        self.focused_board = None;
        self.pre_focus_view = None;
        let boxes: Vec<Rect> = if self.mode == CanvasMode::Uml {
            self.uml_visible_boxes()
        } else {
            self.visible_nodes()
                .into_iter()
                .map(Self::effective_rect)
                .collect()
        };
        let target = Camera::target_for_fit(&boxes, self.visible_canvas_rect());
        if animate {
            self.camera.animate_to(target, now_secs, 0.28);
        } else {
            self.camera.restore(target);
        }
    }

    pub(crate) fn focus_board(&mut self, node_id: &str, now_secs: f64, animate: bool) {
        if self.mode != CanvasMode::Board || self.is_hidden_by_collapse(node_id) {
            return;
        }
        let Some(rect) = self
            .canvas
            .as_ref()
            .and_then(|c| c.nodes.iter().find(|n| n.id == node_id))
            .map(Self::effective_rect)
        else {
            return;
        };
        if self.focused_board.is_none() {
            self.pre_focus_view = Some(self.camera.snapshot());
        }
        self.focused_board = Some(node_id.to_owned());
        self.selected_node = Some(node_id.to_owned());
        let target = Camera::target_for_focus(rect, self.visible_canvas_rect());
        if animate {
            self.camera.animate_to(target, now_secs, 0.30);
        } else {
            self.camera.restore(target);
        }
        self.report_viewer_focus();
    }

    pub(crate) fn unfocus_board(&mut self, restore: bool, now_secs: f64) {
        if self.focused_board.take().is_none() {
            return;
        }
        let prev = self.pre_focus_view.take();
        if restore && let Some(p) = prev {
            self.camera.animate_to(p, now_secs, 0.28);
        }
        self.report_viewer_focus();
    }

    pub(crate) fn focus_node(&mut self, node_id: &str, now_secs: f64) {
        if self.mode == CanvasMode::Ui {
            self.dock_tree.restore(node_id);
            if let Some(pid) = self.dock_tree.find_pane_of(node_id).map(str::to_owned) {
                self.dock_tree.activate_tab(&pid, node_id);
                self.dock_ws.flash_pane = Some(pid);
            }
            self.dock_ws.focused_tab = Some(node_id.to_owned());
            self.selected_node = Some(node_id.to_owned());
            self.persist_dock_layout();
            self.report_viewer_focus();
            return;
        }
        if self.mode == CanvasMode::Board {
            self.focus_board(node_id, now_secs, true);
        } else {
            self.selected_node = Some(node_id.to_owned());
            if let Some(rect) = self
                .canvas
                .as_ref()
                .and_then(|c| c.nodes.iter().find(|n| n.id == node_id))
                .map(Self::effective_rect)
            {
                let target = self
                    .camera
                    .target_for_pan(rect, self.visible_canvas_rect(), Some(1.0));
                self.camera.animate_to(target, now_secs, 0.28);
            }
            self.report_viewer_focus();
        }
        self.flash_nodes.insert(node_id.to_owned());
    }

    pub(crate) fn hop_reading(&mut self, delta: isize, now_secs: f64) {
        let ids: Vec<String> = self
            .reading_order()
            .into_iter()
            .map(|n| n.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let next_idx = match self
            .focused_board
            .as_deref()
            .and_then(|fid| ids.iter().position(|id| id == fid))
        {
            Some(cur) => {
                #[allow(clippy::cast_possible_wrap)]
                let len = ids.len() as isize;
                #[allow(clippy::cast_sign_loss)]
                {
                    ((cur.cast_signed() + delta).rem_euclid(len)) as usize
                }
            }
            None => {
                if delta >= 0 {
                    0
                } else {
                    ids.len() - 1
                }
            }
        };
        if let Some(id) = ids.get(next_idx).cloned() {
            self.focus_board(&id, now_secs, true);
        }
    }

    pub(crate) fn hop_direction(&mut self, dir_x: f32, dir_y: f32, now_secs: f64) {
        let Some(fid) = self.focused_board.clone() else {
            return;
        };
        let Some(cur) = self
            .canvas
            .as_ref()
            .and_then(|c| c.nodes.iter().find(|n| n.id == fid))
            .map(Self::effective_rect)
        else {
            return;
        };
        let origin = cur.center();
        let candidates: Vec<(String, Pos2)> = self
            .visible_nodes()
            .into_iter()
            .filter(|n| n.id != fid)
            .map(|n| (n.id.clone(), Self::effective_rect(n).center()))
            .collect();
        let mut best: Option<(f32, String)> = None;
        for (id, center) in candidates {
            let delta = center - origin;
            let along = delta.x * dir_x + delta.y * dir_y;
            if along <= 1.0 {
                continue;
            }
            let perp = (delta.x * dir_y - delta.y * dir_x).abs();
            let score = along + perp * 1.6;
            if best.as_ref().is_none_or(|(s, _)| score < *s) {
                best = Some((score, id));
            }
        }
        if let Some((_, id)) = best {
            self.focus_board(&id, now_secs, true);
        }
    }

    pub(crate) fn report_viewer_focus(&mut self) {
        if self.canvas_id.is_empty() {
            return;
        }
        let nid = if self.mode == CanvasMode::Board {
            self.focused_board.clone()
        } else {
            self.selected_node.clone()
        };
        let key = (self.canvas_id.clone(), nid.clone());
        if self.last_reported_focus.as_ref() == Some(&key) {
            return;
        }
        self.last_reported_focus = Some(key);
        self.client.send(BackendCommand::ReportView {
            canvas_id: self.canvas_id.clone(),
            node_id: nid,
        });
    }

    pub(crate) fn persist_dock_layout(&mut self) {
        let Some(c) = &mut self.canvas else {
            return;
        };
        let layout = from_dock_tree(&self.dock_tree);
        c.layout = Some(layout.clone());
        self.client.send(BackendCommand::PatchCanvas {
            canvas_id: c.id.clone(),
            patch: layout_patch(&layout),
        });
    }

    pub(crate) fn dispatch_lua_actions(&mut self, node_id: &str, actions: Vec<LuaHostAction>, now_secs: f64) {
        for act in actions {
            match act {
                LuaHostAction::SetState(st) => {
                    if let Some(c) = &mut self.canvas
                        && let Some(n) = c.nodes.iter_mut().find(|x| x.id == node_id)
                    {
                        n.state = Some(st.clone());
                    }
                    self.client.send(BackendCommand::SetNodeState {
                        node_id: node_id.to_owned(),
                        state: st,
                    });
                }
                LuaHostAction::PatchShared {
                    values,
                    replace,
                    deleted,
                } => {
                    if let Some(c) = &mut self.canvas {
                        let shared = c.shared.get_or_insert_with(serde_json::Map::new);
                        if replace {
                            shared.clear();
                        }
                        for (k, v) in &values {
                            if v.is_null() {
                                shared.remove(k);
                            } else {
                                shared.insert(k.clone(), v.clone());
                            }
                        }
                        for k in &deleted {
                            shared.remove(k);
                        }
                        let rev = c.shared_rev.unwrap_or(0) + 1;
                        c.shared_rev = Some(rev);
                        let cid = c.id.clone();
                        self.lua_registry.sync_shared_delta(rev, &values, &deleted);
                        self.client.send(BackendCommand::PatchShared {
                            canvas_id: cid,
                            values,
                            replace,
                        });
                    }
                }
                LuaHostAction::Emit {
                    event_type,
                    payload,
                } => {
                    self.client.send(BackendCommand::EmitUiEvent {
                        node_id: node_id.to_owned(),
                        event_type,
                        payload,
                    });
                }
                LuaHostAction::Notify(text) => {
                    self.toasts.push(now_secs, text, Tone::Accent, None);
                }
                LuaHostAction::SetTitle(title) => {
                    if let Some(c) = &mut self.canvas
                        && let Some(n) = c.nodes.iter_mut().find(|x| x.id == node_id)
                    {
                        n.title.clone_from(&title);
                    }
                    self.client.send(BackendCommand::PatchNode {
                        node_id: node_id.to_owned(),
                        patch: json!({ "title": title }),
                        refresh_canvas: false,
                    });
                }
                LuaHostAction::Open(target) => {
                    let is_local_node = self
                        .canvas
                        .as_ref()
                        .is_some_and(|c| c.nodes.iter().any(|n| n.id == target));
                    if is_local_node {
                        self.focus_node(&target, now_secs);
                    } else if self.client.server_url().is_none() {
                        self.client.send(BackendCommand::LoadCanvas { id: target, focus_node: None });
                    } else if self.canvases.iter().any(|c| c.id == target) {
                        self.load_canvas(&target, None, false, false, None);
                    } else {
                        self.toasts.push(
                            now_secs,
                            format!("Unknown target \"{target}\""),
                            Tone::Warn,
                            None,
                        );
                    }
                }
                LuaHostAction::Focus(target) => {
                    self.focus_node(&target, now_secs);
                }
            }
        }
    }

    pub(crate) fn run_undo(&mut self, is_redo: bool, now_secs: f64) {
        let entry = if is_redo {
            self.history.pop_redo()
        } else {
            self.history.pop_undo()
        };
        let Some(entry) = entry else {
            self.toasts.push(
                now_secs,
                if is_redo {
                    "Nothing to redo"
                } else {
                    "Nothing to undo"
                },
                Tone::Neutral,
                None,
            );
            return;
        };
        let verb = if is_redo { "Redid" } else { "Undid" };
        self.toasts
            .push(now_secs, format!("{verb} {}", entry.label), Tone::Info, None);
        match entry.op {
            UndoOp::MoveNodes {
                canvas_id,
                before,
                after,
            } => {
                let moves = if is_redo { after } else { before };
                if let Some(c) = &mut self.canvas
                    && c.id == canvas_id
                {
                    for m in &moves {
                        if let Some(n) = c.nodes.iter_mut().find(|x| x.id == m.id) {
                            if let Some(x) = m.x {
                                n.x = x;
                            }
                            if let Some(y) = m.y {
                                n.y = y;
                            }
                            if let Some(w) = m.w {
                                n.w = w;
                            }
                            if let Some(h) = m.h {
                                n.h = h;
                            }
                        }
                    }
                }
                self.client.send(BackendCommand::MoveNodes { canvas_id, moves });
            }
            UndoOp::MoveUml {
                canvas_id,
                before,
                after,
            } => {
                let moves = if is_redo { after } else { before };
                self.client.send(BackendCommand::MoveUml { canvas_id, moves });
            }
            UndoOp::DeleteNode { node_id } => {
                if is_redo {
                    self.client.send(BackendCommand::DeleteNode { node_id });
                } else {
                    self.client.send(BackendCommand::RestoreNode { node_id });
                }
            }
            UndoOp::DockLayout {
                canvas_id,
                before,
                after,
            } => {
                let layout = if is_redo { after } else { before };
                if self.canvas_id == canvas_id
                    && let Some(c) = &mut self.canvas
                {
                    c.layout = Some(layout.clone());
                    self.dock_tree = to_dock_tree(Some(&layout), &c.nodes);
                }
                self.client.send(BackendCommand::PatchCanvas {
                    canvas_id,
                    patch: layout_patch(&layout),
                });
            }
        }
    }

    pub(crate) fn add_starter_node(&mut self, kind: NodeKind, pos: Option<Pos2>) {
        let cid = self.canvas_id.clone();
        let (title, content) = match kind {
            NodeKind::Ui => (
                "New Lua App",
                "-- Interactive Lua UI board\nfunction render(ui, canvas)\n  local st = canvas.state.get()\n  ui.column(function()\n    ui.heading(canvas.node.title)\n    ui.input(\"note\", { placeholder = \"Type something…\" })\n    ui.button(\"Emit\", { tone = \"accent\" }, function()\n      canvas.emit(\"submit\", { note = canvas.state.get().note })\n      canvas.notify(\"Sent!\")\n    end)\n  end)\nend\n",
            ),
            NodeKind::Html => (
                "New HTML Board",
                "<!doctype html>\n<html>\n<body style=\"margin:0;padding:32px;background:#0e0e0f;color:#c2c0b6;font-family:monospace\">\n  <h2 style=\"color:#d8d6cc\">HTML Mockup</h2>\n  <p>Edit this source to update the 2x DPR snapshot.</p>\n</body>\n</html>\n",
            ),
            NodeKind::Diagram => (
                "New Diagram",
                "flowchart LR\n  A[Start] --> B[Process]\n  B --> C[Done]\n",
            ),
            NodeKind::Card => ("New Card", "Markdown details shown in the Inspector."),
            NodeKind::Box => ("", ""),
            NodeKind::Group => ("New Subgraph", "Subgraph description."),
            NodeKind::Note => ("Note", "Double-click or press ✎ to edit this Markdown note."),
        };
        let mut body = json!({
            "type": kind.label(),
            "title": title,
            "content": content,
            "author": "user",
        });
        if let Some(p) = pos {
            body["x"] = json!(p.x.round());
            body["y"] = json!(p.y.round());
        }
        self.client
            .send(BackendCommand::CreateNode { canvas_id: cid, body });
    }

    pub(crate) fn build_trail(&self) -> Vec<TrailItem> {
        if !self.trail.is_empty() {
            return self.trail.clone();
        }
        let mut out = Vec::new();
        let mut pid = self.canvas.as_ref().and_then(|c| c.parent_canvas_id.clone());
        let mut seen = HashSet::from([self.canvas_id.clone()]);
        while let Some(id) = pid {
            if !seen.insert(id.clone()) {
                break;
            }
            let summary = self.canvases.iter().find(|c| c.id == id);
            out.insert(
                0,
                TrailItem {
                    id: id.clone(),
                    name: summary.map_or_else(|| id.clone(), |c| c.name.clone()),
                    from_node_id: None,
                },
            );
            pid = summary.and_then(|c| c.parent_canvas_id.clone());
        }
        out
    }

    pub(crate) fn open_sub_canvas(&mut self, sub_id: &str, from_node_id: Option<String>) {
        let mut trail = self.build_trail();
        let cur_name = self
            .canvas
            .as_ref()
            .map_or_else(|| self.canvas_id.clone(), |c| c.name.clone());
        trail.push(TrailItem {
            id: self.canvas_id.clone(),
            name: cur_name,
            from_node_id,
        });
        self.load_canvas(sub_id, None, true, false, Some(trail));
    }

    pub(crate) fn sync_nav_entry(&mut self) {
        if let Some(entry) = self.nav.get_mut(self.nav_index)
            && entry.id == self.canvas_id
        {
            if let Some(c) = &self.canvas {
                entry.name.clone_from(&c.name);
            }
            entry.trail.clone_from(&self.trail);
            entry.view = self.camera.snapshot();
        }
    }

    pub(crate) fn push_nav_if_needed(&mut self) {
        if let Some(cur) = self.nav.get(self.nav_index)
            && cur.id == self.canvas_id
        {
            return;
        }
        if self.nav_index + 1 < self.nav.len() {
            self.nav.truncate(self.nav_index + 1);
        }
        let name = self
            .canvas
            .as_ref()
            .map_or_else(|| self.canvas_id.clone(), |c| c.name.clone());
        self.nav.push(NavEntry {
            id: self.canvas_id.clone(),
            name,
            trail: self.trail.clone(),
            view: self.camera.snapshot(),
        });
        if self.nav.len() > 50 {
            self.nav.remove(0);
        }
        self.nav_index = self.nav.len().saturating_sub(1);
    }

    pub(crate) fn go_nav(&mut self, delta: isize) {
        #[allow(clippy::cast_possible_wrap)]
        let target = self.nav_index as isize + delta;
        if target < 0 {
            return;
        }
        #[allow(clippy::cast_sign_loss)]
        let next = target as usize;
        if next >= self.nav.len() {
            return;
        }
        self.sync_nav_entry();
        self.nav_index = next;
        let entry = self.nav[next].clone();
        self.saved_views.insert(entry.id.clone(), entry.view);
        self.load_canvas(&entry.id, None, true, true, Some(entry.trail));
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_ui_dock_workspace(&mut self, ui: &mut egui::Ui, now_secs: f64) {
        let Some(canvas) = &self.canvas else {
            return;
        };
        let nodes = canvas.nodes.clone();
        let shared_rev = canvas.shared_rev.unwrap_or(0);
        let shared = canvas.shared.clone().unwrap_or_default();
        let items = dockable_items(&nodes);
        if self.dock_tree.root.is_none() && self.dock_tree.minimized.is_empty() && !items.is_empty() {
            self.dock_tree = DockTree::auto_layout(&items);
        }
        let before_layout = from_dock_tree(&self.dock_tree);
        let palette = self.theme.palette;

        let mut tree = std::mem::take(&mut self.dock_tree);
        let mut ws_state = std::mem::take(&mut self.dock_ws);
        ws_state.headers_on_focus = true;
        let mut lua_actions: Vec<(String, Vec<LuaHostAction>)> = Vec::new();
        let mut textures = std::mem::take(&mut self.textures);
        let mut lua_reg = std::mem::take(&mut self.lua_registry);

        let by_id: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let meta_for = |id: &str| -> Option<aether_components::DockTabMeta> {
            let n = by_id.get(id).copied()?;
            let dot_color = match n.kind {
                NodeKind::Ui => palette.accent_soft,
                NodeKind::Html => palette.info,
                NodeKind::Diagram => palette.ok,
                NodeKind::Note => palette.warn,
                NodeKind::Box | NodeKind::Card | NodeKind::Group => HexColor::parse_or(n.color.as_deref(), palette.highlight).color(),
            };
            let badge = match n.kind {
                NodeKind::Ui | NodeKind::Html => "app",
                other => other.label(),
            };
            Some(aether_components::DockTabMeta {
                title: n.title.clone(),
                badge: badge.to_owned(),
                dot_color,
            })
        };

        self.dock_image_views
            .retain(|id, _| by_id.contains_key(id.as_str()));
        let image_views = &mut self.dock_image_views;
        let theme = self.theme.clone();
        let client = &self.client;
        let mut render_tab = |tab_ui: &mut egui::Ui, tab_id: &str| {
            let Some(n) = by_id.get(tab_id).copied() else {
                return;
            };
            match n.kind {
                NodeKind::Ui => {
                    let acts = lua_reg.render_node(n, shared_rev, &shared, tab_ui, &theme);
                    if !acts.is_empty() {
                        lua_actions.push((n.id.clone(), acts));
                    }
                }
                NodeKind::Html | NodeKind::Diagram => {
                    if textures.failed(n) {
                        let rect = tab_ui.available_rect_before_wrap();
                        aether_components::centered_hint(
                            tab_ui, &theme, rect, "Snapshot unavailable",
                        );
                        return;
                    }
                    let tex = textures.get_or_request(n, client);
                    #[allow(clippy::cast_possible_truncation)]
                    let sz = Vec2::new(n.w as f32, n.h as f32);
                    let view = image_views.entry(n.id.clone()).or_default();
                    aether_components::image_viewport(tab_ui, &theme, tex, sz, view, true);
                }
                NodeKind::Box | NodeKind::Note | NodeKind::Card | NodeKind::Group => {
                    aether_components::scroll_pane(tab_ui, ("dock_md", &n.id), |ui| {
                        aether_components::markdown_view(ui, &theme, &n.content);
                    });
                }
            }
        };

        let dock_actions =
            dock_workspace(ui, &self.theme, &mut tree, &mut ws_state, &meta_for, &mut render_tab);

        self.dock_tree = tree;
        self.dock_ws = ws_state;
        self.textures = textures;
        self.lua_registry = lua_reg;

        for (nid, acts) in lua_actions {
            self.dispatch_lua_actions(&nid, acts, now_secs);
        }

        let mut layout_changed = false;
        for act in dock_actions {
            match act {
                aether_components::DockAction::FocusTab(id) => {
                    self.selected_node = Some(id);
                    self.report_viewer_focus();
                }
                aether_components::DockAction::EditTab(_) | aether_components::DockAction::DeleteTab(_)
                    if self.client.server_url().is_none() => {
                    self.toasts.push(now_secs, "Board editing is disabled in this export.", Tone::Info, None);
                }
                aether_components::DockAction::OpenTab(id) if self.client.server_url().is_none() => {
                    self.dock_ws.maximized_pane = self.dock_tree.find_pane_of(&id).map(str::to_owned);
                }
                aether_components::DockAction::EditTab(id) => self.open_editor(&id),
                aether_components::DockAction::OpenTab(id) => {
                    if let Some(node) = by_id.get(id.as_str()) {
                        self.open_standalone(ui.ctx(), node);
                    }
                }
                aether_components::DockAction::DeleteTab(id) => {
                    self.confirm_delete_node = Some(id);
                }
                aether_components::DockAction::LayoutChanged => {
                    layout_changed = true;
                }
            }
        }
        if layout_changed {
            let after_layout = from_dock_tree(&self.dock_tree);
            if before_layout != after_layout {
                self.history.push(
                    "dock layout",
                    UndoOp::DockLayout {
                        canvas_id: self.canvas_id.clone(),
                        before: before_layout,
                        after: after_layout,
                    },
                );
                self.persist_dock_layout();
            }
        }
    }

    pub(crate) fn open_standalone(&self, ctx: &egui::Context, node: &Node) {
        let endpoint = if node.kind == NodeKind::Html {
            "app"
        } else {
            "render"
        };
        let Some(server) = self.client.server_url() else { return };
        let url = server.http_url(&format!(
            "/api/nodes/{}/{endpoint}",
            url_encode(&node.id),
        ));
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }

    // Capture Shift at press time so releasing it mid-drag cannot start a
    // pan, move a node, or create a box. Paint the result above the nodes.
    fn region_zoom(&mut self, ui: &mut egui::Ui, now_secs: f64) -> Option<Rect> {
        let bounds = ui.clip_rect();
        let ready = !self.annotating && ui.rect_contains_pointer(bounds)
            && ui.input(|i| i.modifiers.shift);
        if ready && ui.input(|i| i.pointer.primary_pressed()) {
            self.zoom_start = ui.input(|i| i.pointer.press_origin());
            self.camera.restore(self.camera.snapshot());
        }
        if ready || self.zoom_start.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let start = self.zoom_start?;
        ui.disable();
        ui.set_opacity(1.0);
        let (end, released, down) = ui.input(|i| (
            i.pointer.interact_pos(), i.pointer.primary_released(), i.pointer.primary_down(),
        ));
        if !down || released {
            self.zoom_start = None;
        }
        let rect = Rect::from_two_pos(start, bounds.clamp(end?));
        if rect.width().min(rect.height()) < 6.0 {
            return None;
        }
        if released {
            self.unfocus_board(false, now_secs);
            let target = self.camera.target_for_region(rect, self.visible_canvas_rect());
            self.camera.animate_to(target, now_secs, 0.24);
            ui.ctx().request_repaint();
        }
        down.then_some(rect)
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, now_secs: f64) {
        if self.zoom_start.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.zoom_start = None;
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let cmd_or_ctrl = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl);
        let shift = ctx.input(|i| i.modifiers.shift);

        if ctx.input(|i| i.key_pressed(egui::Key::Delete))
            && let Some(id) = &self.selected_node
            && self.canvas.as_ref().and_then(|c| c.node(id)).is_some_and(|n| n.kind == NodeKind::Box)
        {
            self.confirm_delete_node = Some(id.clone());
            return;
        }

        if cmd_or_ctrl && ctx.input(|i| i.key_pressed(egui::Key::K)) {
            self.open_switcher();
            return;
        }
        if cmd_or_ctrl && ctx.input(|i| i.key_pressed(egui::Key::Z)) {
            self.run_undo(shift, now_secs);
            return;
        }
        if cmd_or_ctrl && ctx.input(|i| i.key_pressed(egui::Key::Y)) {
            self.run_undo(true, now_secs);
            return;
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)) {
            self.go_nav(-1);
            return;
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)) {
            self.go_nav(1);
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.annotating {
                self.set_annotating(false);
            } else if self.linking || self.link_from.is_some() || self.drawing_boxes {
                self.set_linking(false);
            } else if self.dock_ws.maximized_pane.is_some() {
                self.dock_ws.maximized_pane = None;
            } else if self.focused_board.is_some() {
                self.unfocus_board(true, now_secs);
            } else if self.selected_node.is_some() {
                self.selected_node = None;
                self.dock_ws.focused_tab = None;
                self.report_viewer_focus();
            } else if self.uml_sel.is_some() {
                self.uml_sel = None;
            }
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::F)) {
            self.fit_all(true, now_secs);
        } else if ctx.input(|i| i.key_pressed(egui::Key::L)) && self.mode != CanvasMode::Ui {
            self.set_linking(!self.linking);
        } else if ctx.input(|i| i.key_pressed(egui::Key::A)) && self.mode != CanvasMode::Ui {
            self.set_annotating(!self.annotating);
        } else if self.annotating {
            if ctx.input(|i| i.key_pressed(egui::Key::P)) {
                self.ann_tool = AnnTool::Pin;
            } else if ctx.input(|i| i.key_pressed(egui::Key::B)) {
                self.ann_tool = AnnTool::Stroke;
            } else if ctx.input(|i| i.key_pressed(egui::Key::R)) {
                self.ann_tool = AnnTool::Arrow;
            } else if ctx.input(|i| i.key_pressed(egui::Key::X)) {
                self.ann_tool = AnnTool::Rect;
            } else if ctx.input(|i| i.key_pressed(egui::Key::T)) {
                self.ann_tool = AnnTool::Text;
            }
        } else if self.mode == CanvasMode::Board {
            if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
                self.hop_reading(if shift { -1 } else { 1 }, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.hop_direction(1.0, 0.0, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.hop_direction(-1.0, 0.0, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.hop_direction(0.0, -1.0, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.hop_direction(0.0, 1.0, now_secs);
            }
        } else if self.mode == CanvasMode::Diagram {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.step_flow(1, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.step_flow(-1, now_secs);
            } else if ctx.input(|i| i.key_pressed(egui::Key::Backspace)) {
                let trail = self.build_trail();
                if let Some(parent) = trail.last().cloned() {
                    let next_trail = trail[..trail.len() - 1].to_vec();
                    self.load_canvas(&parent.id, parent.from_node_id, true, false, Some(next_trail));
                }
            }
        }
    }

    pub(crate) fn step_flow(&mut self, delta: isize, now_secs: f64) {
        let Some(fid) = self.flow_id.clone() else {
            return;
        };
        let Some(step_node) = self.canvas.as_ref().and_then(|c| {
            let flow = c.flows.as_deref()?.iter().find(|f| f.id == fid)?;
            if flow.steps.is_empty() {
                return None;
            }
            #[allow(clippy::cast_possible_wrap)]
            let next = (self.flow_step as isize + delta)
                .clamp(0, flow.steps.len().saturating_sub(1) as isize);
            #[allow(clippy::cast_sign_loss)]
            {
                self.flow_step = next as usize;
                flow.steps.get(self.flow_step).map(|s| s.node_id.clone())
            }
        }) else {
            return;
        };
        self.focus_node(&step_node, now_secs);
    }

    pub(crate) fn active_annotations(&self) -> Vec<&Annotation> {
        self.canvas
            .as_ref()
            .and_then(|c| c.annotations.as_deref())
            .map_or_default(|anns| {
                anns.iter()
                    .filter(|a| a.status != AnnotationStatus::Resolved)
                    .collect()
            })
    }
}

impl AppView for CanvasAppView {
    fn title(&self) -> &str {
        &self.view_title
    }

    fn refresh(&mut self) {
        self.textures.retry_failed();
        if !self.canvas_id.is_empty() {
            self.client.send(BackendCommand::LoadCanvas {
                id: self.canvas_id.clone(),
                focus_node: None,
            });
            self.client.send(BackendCommand::ListCanvases {
                session: self.browse_scope.clone(),
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let full = ui.available_rect_before_wrap();
        self.ui_rect = full;

        self.client.bind_context(&ctx);
        self.process_backend_updates(&ctx);
        self.camera.step(&ctx);

        let now_secs = ctx.input(|i| i.time);
        self.handle_shortcuts(&ctx, now_secs);

        // Background fill
        ui.painter().rect_filled(full, 0.0, self.theme.palette.bg);

        if self.mode == CanvasMode::Ui {
            let top = if full.width() < 1300.0 { 98.0 } else { 58.0 };
            let padded = Rect::from_min_max(
                Pos2::new(full.left() + 12.0, full.top() + top),
                Pos2::new(full.right() - 12.0, full.bottom() - 12.0),
            );
            let mut dock_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(padded)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            self.render_ui_dock_workspace(&mut dock_ui, now_secs);
        } else {
            let insp_w = if self.inspector_open() { 382.0 } else { 0.0 };
            let main_rect = Rect::from_min_max(
                full.min,
                Pos2::new(
                    (full.right() - insp_w).max(full.left() + 120.0),
                    full.bottom(),
                ),
            );
            let mut canvas_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(main_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            canvas_ui.set_clip_rect(main_rect);

            let region = self.region_zoom(&mut canvas_ui, now_secs);
            if self.mode == CanvasMode::Uml {
                self.render_uml_canvas(&mut canvas_ui, now_secs);
            } else {
                self.render_infinite_canvas(&mut canvas_ui, now_secs);
            }
            if let Some(rect) = region {
                let accent = self.theme.palette.accent_hi;
                canvas_ui.painter().rect_filled(rect, 2.0, accent.gamma_multiply(0.16));
                canvas_ui.painter().rect_stroke(
                    rect, 2.0, egui::Stroke::new(1.5, accent), egui::StrokeKind::Inside,
                );
            }

            if insp_w > 0.0 {
                let insp_rect = Rect::from_min_max(
                    Pos2::new(
                        full.right() - 382.0,
                        full.top() + if full.width() < 1300.0 { 98.0 } else { 56.0 },
                    ),
                    Pos2::new(full.right() - 12.0, full.bottom() - 12.0),
                );
                let mut insp_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(insp_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                self.render_inspector(&mut insp_ui, now_secs);
            }
        }

        self.render_hint(&ctx);
        self.render_toolbar(&ctx, now_secs);
        self.render_subbars(&ctx, now_secs);
        self.render_overlays(&ctx, now_secs);

        if let Some(tag) = self.toasts.show(&ctx, &self.theme)
            && let Some(rest) = tag.strip_prefix("show:")
        {
            if let Some((cid, nid)) = rest.split_once(':') {
                self.load_canvas(cid, Some(nid.to_owned()), false, false, None);
            } else {
                self.load_canvas(rest, None, false, false, None);
            }
        }
    }
}
