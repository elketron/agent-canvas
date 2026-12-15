//! Infinite 2D canvas renderer for `Board` and `Diagram` modes + Annotations overlay.

use std::collections::{HashMap, HashSet};

use aether_components::{Weight, with_alpha};
use canvas_core::{AnnotationKind, AnnotationStatus, CanvasMode, Node, NodeKind, NodeMove};
use egui::{Align2, Color32, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, UiBuilder, Vec2};
use serde_json::json;

use crate::app_view::CanvasAppView;
use crate::client::BackendCommand;
use crate::state::{AnnTool, AnnotDraft, CanvasDrag, CanvasDragKind, UndoOp};
use crate::values::HexColor;
use crate::views::chrome::{Icon, badge_pill_sized, icon_button_sized};
use crate::views::font_px;

const HEADER_H: f32 = 26.0;

// Constrain the actual glyph layout, not just its clip rectangle: a clipped
// line can otherwise leave half a glyph or bleed into the adjacent controls.
fn fitted_text(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    painter.layout_job(job)
}

struct HighlightSet {
    active: bool,
    hot_nodes: HashSet<String>,
    hot_edges: HashSet<String>,
}

impl CanvasAppView {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_infinite_canvas(&mut self, ui: &mut egui::Ui, now_secs: f64) {
        let p = self.theme.palette;
        let canvas_rect = ui.available_rect_before_wrap();
        let painter = ui.painter().with_clip_rect(canvas_rect);

        // Background dot grid
        painter.rect_filled(canvas_rect, 0.0, p.bg);
        // Square dots tessellate much more cheaply than circles, which matters while
        // zooming: at low zoom this grid still covers the whole viewport.
        let step = (24.0 * self.camera.k).max(12.0);
        let start_x = self.camera.x.rem_euclid(step);
        let start_y = self.camera.y.rem_euclid(step);
        let dot = Vec2::splat(1.2);
        let mut x = canvas_rect.left() + start_x;
        while x < canvas_rect.right() {
            let mut y = canvas_rect.top() + start_y;
            while y < canvas_rect.bottom() {
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(x, y), dot),
                    0.0,
                    p.border,
                );
                y += step;
            }
            x += step;
        }

        // Background pan/zoom & double-click interaction
        let bg_id = egui::Id::unique(("infinite_bg", &self.canvas_id));
        let bg_resp = ui.interact(canvas_rect, bg_id, Sense::click_and_drag());
        let connect = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);

        if bg_resp.hovered() {
            let zoom_delta = ui.input(egui::InputState::zoom_delta);
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            let hover_pos = ui.input(|i| i.pointer.hover_pos()).unwrap_or(canvas_rect.center());
            if (zoom_delta - 1.0).abs() > 0.001 {
                self.camera.zoom_at(hover_pos, zoom_delta);
            } else if scroll.y.abs() > 0.1 && ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                let factor = (1.0 + scroll.y * 0.0025).clamp(0.5, 2.0);
                self.camera.zoom_at(hover_pos, factor);
            } else if scroll.length_sq() > 0.1 && !self.annotating {
                self.camera.pan_by(scroll);
            }
        }

        if self.annotating {
            self.handle_annotation_input(ui, &bg_resp);
        } else if self.drawing_boxes {
            if bg_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if bg_resp.clicked() {
                self.link_from = None;
            }
            if bg_resp.drag_started_by(egui::PointerButton::Primary) {
                self.box_start = ui.input(|i| i.pointer.press_origin()).map(|pos| self.camera.to_world(pos));
            }
            if let Some(origin) = self.box_start
                && let Some(end) = bg_resp.interact_pointer_pos()
            {
                let start = self.camera.to_screen(origin);
                let rect = Rect::from_two_pos(start, end);
                painter.rect_stroke(rect, 4.0, Stroke::new(2.0, p.accent_hi), egui::StrokeKind::Inside);
                if bg_resp.drag_stopped() && rect.width().min(rect.height()) >= 6.0 {
                    let r = Rect::from_two_pos(self.camera.to_world(start), self.camera.to_world(end));
                    self.link_from = None;
                    self.client.send(BackendCommand::CreateNode {
                        canvas_id: self.canvas_id.clone(),
                        body: json!({"type":"box","author":"user","x":r.min.x,"y":r.min.y,
                            "w":r.width(),"h":r.height()}),
                    });
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.box_start = None;
            }
        } else {
            if bg_resp.dragged() && self.drag.is_none() {
                self.camera.pan_by(bg_resp.drag_delta());
            }
            if bg_resp.clicked() && self.drag.is_none() {
                if self.focused_board.is_some() {
                    self.unfocus_board(true, now_secs);
                } else if self.selected_node.is_some() {
                    self.selected_node = None;
                    self.report_viewer_focus();
                }
                self.link_from = None;
            }
            if bg_resp.double_clicked()
                && let Some(pos) = bg_resp.interact_pointer_pos()
            {
                let world = self.camera.to_world(pos);
                self.add_starter_node(NodeKind::Note, Some(world));
            }
        }

        let Some(canvas) = self.canvas.clone() else {
            aether_components::centered_hint(ui, &self.theme, canvas_rect, "Loading canvas…");
            return;
        };

        if canvas.nodes.is_empty() && !self.drawing_boxes && !self.annotating {
            let center = canvas_rect.center();
            painter.text(
                Pos2::new(center.x, center.y - 32.0),
                Align2::CENTER_CENTER,
                "This canvas is empty",
                Weight::SemiBold.font(15.0),
                self.theme.palette.fg,
            );
            let sub = Weight::Regular.font(self.theme.type_scale.body);
            painter.text(
                Pos2::new(center.x, center.y + 4.0),
                Align2::CENTER_CENTER,
                "Ask your agent to draw something — e.g. “mock up the settings page",
                sub.clone(),
                self.theme.palette.fg_dim,
            );
            painter.text(
                Pos2::new(center.x, center.y + 22.0),
                Align2::CENTER_CENTER,
                "on the canvas” or “diagram this app’s architecture on the canvas”.",
                sub.clone(),
                self.theme.palette.fg_dim,
            );
            painter.text(
                Pos2::new(center.x, center.y + 52.0),
                Align2::CENTER_CENTER,
                "Or double-click anywhere to add a note.",
                sub,
                self.theme.palette.fg_dim,
            );
        }

        let hl = self.compute_highlight_set(&canvas);

        // Draw groups first, then non-groups in order
        let mut draw_order: Vec<&Node> = canvas
            .nodes
            .iter()
            .filter(|n| !self.is_hidden_by_collapse(&n.id))
            .collect();
        draw_order.sort_by_key(|n| u8::from(n.kind != NodeKind::Group));
        self.draw_edges(ui, &painter, &canvas, &hl, &draw_order);

        let mut clicked_node: Option<(String, bool)> = None;
        let mut edit_node: Option<String> = None;
        let mut delete_node: Option<String> = None;
        let mut toggle_group: Option<(String, bool)> = None;
        let mut dive_canvas: Option<(String, String)> = None;
        let mut inspect_node: Option<String> = None;
        let mut lua_actions: Vec<(String, Vec<aether_lua_ui::LuaHostAction>)> = Vec::new();

        for node in draw_order {
            let world_rect = Self::effective_rect(node);
            let screen_rect = self.camera.rect_to_screen(world_rect);
            if !screen_rect.intersects(canvas_rect) {
                continue;
            }
            let is_sel = self.selected_node.as_deref() == Some(node.id.as_str());
            let is_focused = self.mode == CanvasMode::Board
                && self.focused_board.as_deref() == Some(node.id.as_str());
            let is_dim = hl.active && !hl.hot_nodes.contains(&node.id);
            let is_link_src = self.link_from.as_deref() == Some(node.id.as_str());
            let is_flash = self.flash_nodes.remove(&node.id);

            let card_accent = HexColor::parse_or(node.color.as_deref(), p.accent_soft).color();
            let fill = if node.kind == NodeKind::Group {
                with_alpha(p.panel, 0xCC)
            } else if is_sel || is_focused {
                p.panel_alt
            } else {
                p.panel
            };
            let stroke_col = if is_link_src {
                p.ok
            } else if is_flash || is_focused || is_sel {
                p.accent_hi
            } else if node.author == canvas_core::Author::User {
                p.accent_border
            } else {
                p.border_strong
            };
            let alpha_mul = if is_dim { 0.32 } else { 1.0 };
            let fill_c = fill.gamma_multiply(alpha_mul);
            let stroke_c = stroke_col.gamma_multiply(alpha_mul);

            let radius = CornerRadius::same(if node.kind == NodeKind::Group {
                14
            } else {
                10
            });
            painter.rect_filled(screen_rect, radius, fill_c);
            painter.rect_stroke(
                screen_rect,
                radius,
                Stroke::new(if is_focused || is_sel { 1.5 } else { 1.0 }, stroke_c),
                egui::StrokeKind::Inside,
            );

            if is_focused && node.kind != NodeKind::Card {
                painter.rect_filled(
                    Rect::from_min_size(screen_rect.min, Vec2::new(4.0, screen_rect.height())),
                    0.0,
                    p.accent_hi.gamma_multiply(alpha_mul),
                );
            }

            if node.kind == NodeKind::Box {
                let label = painter.layout(
                    node.title.clone(),
                    Weight::SemiBold.font(15.0 * self.camera.k),
                    p.fg_bright.gamma_multiply(alpha_mul),
                    (screen_rect.width() - 8.0).max(1.0),
                );
                painter.with_clip_rect(screen_rect.intersect(canvas_rect)).galley(
                    screen_rect.center() - label.size() * 0.5, label, Color32::PLACEHOLDER,
                );
                if !self.annotating {
                    let resp = ui.interact(screen_rect, egui::Id::unique(("box", &node.id)), Sense::click_and_drag());
                    if resp.drag_started() {
                        self.start_node_drag(node, CanvasDragKind::Move, resp.interact_pointer_pos());
                    }
                    if resp.double_clicked() && !connect {
                        edit_node = Some(node.id.clone());
                    } else if resp.clicked() {
                        clicked_node = Some((node.id.clone(), false));
                    }
                }
                self.resize_handle(ui, &painter, node, screen_rect, alpha_mul);
                continue;
            }
            let hdr_h = (HEADER_H * self.camera.k).clamp(4.0, 32.0);
            let hdr_rect = Rect::from_min_size(screen_rect.min, Vec2::new(screen_rect.width(), hdr_h.min(screen_rect.height())));
            painter.rect_filled(
                hdr_rect.shrink(1.0),
                CornerRadius {
                    nw: if node.kind == NodeKind::Group { 14 } else { 10 },
                    ne: if node.kind == NodeKind::Group { 14 } else { 10 },
                    sw: 0,
                    se: 0,
                },
                p.surface.gamma_multiply(alpha_mul),
            );
            if node.kind == NodeKind::Card && screen_rect.height() > 18.0 {
                painter.vline(
                    screen_rect.left() + 1.5,
                    screen_rect.top() + 8.0..=screen_rect.bottom() - 8.0,
                    Stroke::new(3.0, card_accent.gamma_multiply(alpha_mul)),
                );
            }
            painter.line_segment(
                [
                    Pos2::new(hdr_rect.left(), hdr_rect.bottom()),
                    Pos2::new(hdr_rect.right(), hdr_rect.bottom()),
                ],
                Stroke::new(1.0, p.border.gamma_multiply(alpha_mul)),
            );

            // Header interaction (drag to move, click to select/focus)
            if !self.annotating {
                let hdr_resp = ui.interact(
                    hdr_rect.shrink2(Vec2::new(2.0, 0.0)),
                    egui::Id::unique(("node_hdr", &node.id)),
                    Sense::click_and_drag(),
                );
                if hdr_resp.drag_started() {
                    self.start_node_drag(node, CanvasDragKind::Move, hdr_resp.interact_pointer_pos());
                }
                if hdr_resp.clicked() {
                    let alt = ui.input(|i| i.modifiers.alt);
                    clicked_node = Some((node.id.clone(), alt));
                }
            }

            // Header contents when large enough to read; below that the strip stays a bar.
            if hdr_h >= 9.0 && screen_rect.width() > 64.0 {
                let mut h_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(hdr_rect.shrink2(Vec2::new(6.0, 1.0)))
                        .layout(Layout::left_to_right(egui::Align::Center)),
                );
                h_ui.set_clip_rect(hdr_rect.intersect(canvas_rect));
                h_ui.spacing_mut().item_spacing.x = 5.0;

                if node.kind == NodeKind::Group {
                    let glyph = if node.collapsed == Some(true) { "▸" } else { "▾" };
                    if h_ui
                        .add(
                            egui::Button::new(glyph)
                                .min_size(Vec2::splat(18.0))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        toggle_group = Some((node.id.clone(), node.collapsed != Some(true)));
                    }
                }

                let badge_lbl = match node.kind {
                    NodeKind::Card => node.group.as_deref().unwrap_or("node"),
                    NodeKind::Group => node.group.as_deref().unwrap_or("subgraph"),
                    other => other.label(),
                };
                let mut badge_text = badge_lbl.to_uppercase();
                if node.author == canvas_core::Author::User {
                    badge_text.push_str(" · YOU");
                }
                let card = node.kind == NodeKind::Card;
                let actions = screen_rect.width() > 140.0 && !self.annotating
                    && (!card || is_sel || ui.rect_contains_pointer(screen_rect));
                let act = font_px(20.0, self.camera.k, 7.0, 22.0).min(hdr_h - 2.0);
                let buttons = if card { 4.0 } else { 3.0 };
                let reserved = if actions { (act + 2.0) * buttons + 4.0 } else { 0.0 };
                let badge_size = font_px(9.0, self.camera.k, 7.0, 10.5);
                let badge_width = painter.layout_no_wrap(
                    badge_text.clone(), Weight::Bold.font(badge_size), card_accent,
                ).size().x + 15.0;
                let title_font = Weight::SemiBold.font(font_px(12.0, self.camera.k, 8.5, 14.0));
                let title_space = h_ui.available_width() - reserved;
                let show_badge = hdr_h >= 13.0 && badge_width < title_space * 0.4
                    && (!card || painter.layout_no_wrap(node.title.clone(), title_font.clone(), p.fg_bright)
                        .size().x + badge_width <= title_space);
                if show_badge {
                    badge_pill_sized(
                        &mut h_ui, &self.theme, &badge_text,
                        card_accent.gamma_multiply(alpha_mul), badge_size,
                    );
                }
                let title_rect = h_ui.available_rect_before_wrap();
                let title_width = title_rect.width() - reserved;
                let mut title_end = title_rect.left();
                if title_width > 8.0 {
                    let title = fitted_text(
                        &painter, &node.title,
                        title_font,
                        p.fg_bright.gamma_multiply(alpha_mul), title_width, 1,
                    );
                    title_end += title.size().x;
                    h_ui.painter().galley(
                        Pos2::new(title_rect.left(), hdr_rect.center().y - title.size().y * 0.5),
                        title, Color32::PLACEHOLDER,
                    );
                }
                if actions {
                    h_ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button_sized(ui, &self.theme, Icon::Close, "Delete", act).clicked()
                        {
                            delete_node = Some(node.id.clone());
                        }
                        if icon_button_sized(ui, &self.theme, Icon::Pencil, "Edit", act).clicked()
                        {
                            edit_node = Some(node.id.clone());
                        }
                        if node.kind != NodeKind::Group
                            && icon_button_sized(ui, &self.theme, Icon::Open, "Open standalone", act)
                                .clicked()
                        {
                            self.open_standalone(ui.ctx(), node);
                        }
                        if node.kind == NodeKind::Card
                            && icon_button_sized(ui, &self.theme, Icon::Info, "Inspect", act)
                                .clicked()
                        {
                            inspect_node = Some(node.id.clone());
                        }
                        if let Some(sub_id) = &node.sub_canvas_id
                            && node.kind == NodeKind::Group
                            && icon_button_sized(ui, &self.theme, Icon::Dive, "Dive in", act)
                                .clicked()
                        {
                            dive_canvas = Some((sub_id.clone(), node.id.clone()));
                        }
                        if self.mode == CanvasMode::Board
                            && !matches!(node.kind, NodeKind::Card | NodeKind::Group)
                            && screen_rect.width() > 240.0
                        {
                            let id = painter.layout_no_wrap(node.id.clone(),
                                Weight::Regular.font(font_px(9.0, self.camera.k, 7.0, 10.0)), p.fg_faint);
                            let right = ui.available_rect_before_wrap().right();
                            if right - title_end > id.size().x + 8.0 {
                                ui.painter().galley(
                                    Pos2::new(right - id.size().x, hdr_rect.center().y - id.size().y * 0.5),
                                    id, Color32::PLACEHOLDER,
                                );
                            }
                        }
                    });
                }
            }

            // Node body
            let body_rect = Rect::from_min_max(
                Pos2::new(screen_rect.left() + 1.0, hdr_rect.bottom() + 1.0),
                Pos2::new(screen_rect.right() - 1.0, screen_rect.bottom() - 1.0),
            );
            if body_rect.width() > 6.0 && body_rect.height() > 6.0 {
                let clipped_body = body_rect.intersect(canvas_rect);
                if clipped_body.width() > 1.0 && clipped_body.height() > 1.0 {
                    self.paint_node_body(
                        ui,
                        &canvas,
                        node,
                        body_rect,
                        clipped_body,
                        alpha_mul,
                        &mut lua_actions,
                    );
                }
                if !self.annotating {
                    let body_resp = ui.interact(
                        body_rect,
                        egui::Id::unique(("node_body", &node.id)),
                        Sense::click(),
                    );
                    if body_resp.clicked() {
                        let alt = ui.input(|i| i.modifiers.alt);
                        clicked_node = Some((node.id.clone(), alt));
                    }
                    if body_resp.double_clicked() && !connect && node.kind == NodeKind::Note {
                        edit_node = Some(node.id.clone());
                    }
                }
            }

            self.resize_handle(ui, &painter, node, screen_rect, alpha_mul);
        }

        // Ongoing node drag / resize update
        self.update_node_drag(ui);

        // Annotations overlay
        self.render_annotations(ui, &painter, &canvas);

        // Process deferred UI actions
        for (nid, acts) in lua_actions {
            self.dispatch_lua_actions(&nid, acts, now_secs);
        }
        if let Some((nid, alt)) = clicked_node {
            self.handle_node_click(&nid, alt, connect, now_secs);
        }
        if let Some(nid) = inspect_node {
            self.selected_node = Some(nid);
            self.report_viewer_focus();
        }
        if let Some(nid) = edit_node {
            self.open_editor(&nid);
        }
        if let Some(nid) = delete_node {
            self.confirm_delete_node = Some(nid);
        }
        if let Some((gid, collapsed)) = toggle_group {
            if let Some(c) = &mut self.canvas
                && let Some(g) = c.nodes.iter_mut().find(|n| n.id == gid)
            {
                g.collapsed = Some(collapsed);
            }
            self.client.send(BackendCommand::PatchNode {
                node_id: gid,
                patch: json!({ "collapsed": collapsed }),
                refresh_canvas: true,
            });
        }
        if let Some((sub_id, from_nid)) = dive_canvas {
            self.open_sub_canvas(&sub_id, Some(from_nid));
        }
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    fn paint_node_body(
        &mut self,
        ui: &mut egui::Ui,
        canvas: &canvas_core::Canvas,
        node: &Node,
        body_rect: Rect,
        clipped_body: Rect,
        alpha_mul: f32,
        lua_actions: &mut Vec<(String, Vec<aether_lua_ui::LuaHostAction>)>,
    ) {
        let p = self.theme.palette;
        let painter = ui.painter().with_clip_rect(clipped_body);
        let k = self.camera.k;

        match node.kind {
            NodeKind::Html | NodeKind::Diagram => {
                if let Some(tex) = self.textures.get_or_request(node, &self.client) {
                    painter.image(
                        tex.id(),
                        body_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE.gamma_multiply(alpha_mul),
                    );
                } else {
                    painter.rect_filled(body_rect, 0.0, p.bg_deep.gamma_multiply(alpha_mul));
                    painter.text(
                        body_rect.center(),
                        Align2::CENTER_CENTER,
                        if self.textures.failed(node) {
                            "Snapshot unavailable"
                        } else {
                            "Rendering 2× snapshot…"
                        },
                        Weight::Regular.font(font_px(11.0, k, 8.0, 13.0)),
                        p.fg_faint.gamma_multiply(alpha_mul),
                    );
                }
            }
            NodeKind::Box => {} // Painted without a header.
            NodeKind::Note => {
                let note_bg = if node.author == canvas_core::Author::User {
                    p.accent_deep
                } else {
                    HexColor::parse_or(Some("#1a1710"), p.panel).color()
                };
                painter.rect_filled(body_rect, 0.0, note_bg.gamma_multiply(alpha_mul));
                let pad = font_px(10.0, k, 4.0, 14.0);
                let wrap = (body_rect.width() - pad * 2.0).max(20.0);
                let wrap_q = (wrap / 4.0).round().max(1.0) as u32;
                let scale_q = (k.clamp(0.1, 2.0) * 10.0).round().max(1.0) as u32;
                let key = node.id.clone();
                let stale = self
                    .markdown_cache
                    .get(&key)
                    .is_none_or(|(rev, w, s, _)| {
                        *rev != node.rev || *w != wrap_q || *s != scale_q
                    });
                if stale {
                    let doc = aether_components::markdown::layout(
                        ui.ctx(),
                        &self.theme,
                        &node.content,
                        wrap_q as f32 * 4.0,
                        scale_q as f32 / 10.0,
                    );
                    self.markdown_cache
                        .insert(key.clone(), (node.rev, wrap_q, scale_q, doc));
                }
                if let Some((_, _, _, doc)) = self.markdown_cache.get(&key) {
                    doc.paint(&painter, body_rect.min + Vec2::splat(pad));
                }
            }
            NodeKind::Card => {
                let pad = font_px(10.0, k, 4.0, 14.0);
                let inner = body_rect.shrink2(Vec2::new(pad, pad * 0.65));
                if inner.width() < 12.0 || inner.height() < 9.0 {
                    return;
                }
                let painter = painter.with_clip_rect(inner.intersect(clipped_body));
                let sub = node
                    .subtitle
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| node.content.lines().next())
                    .unwrap_or("");
                let sub_font = Weight::Regular.font(font_px(11.5, k, 8.0, 13.5));
                let foot_font = Weight::Regular.font(font_px(10.0, k, 7.5, 11.5));
                let (line_h, foot_h) = ui.fonts_mut(|f| (f.row_height(&sub_font), f.row_height(&foot_font)));
                let footer = inner.height() >= line_h + foot_h + 4.0;
                let available = inner.height() - if footer { foot_h + 4.0 } else { 0.0 };
                let rows = if available >= 3.0 * line_h { 3 } else if available >= 2.0 * line_h { 2 } else { 1 };
                let galley = fitted_text(&painter, sub, sub_font, p.fg.gamma_multiply(alpha_mul), inner.width(), rows);
                painter.galley(inner.min, galley, Color32::PLACEHOLDER);
                if !footer {
                    return;
                }

                let incoming = canvas
                    .edges
                    .iter()
                    .filter(|e| e.to == node.id)
                    .count();
                let outgoing = canvas
                    .edges
                    .iter()
                    .filter(|e| e.from == node.id)
                    .count();
                let mut right = inner.right() - 3.0;
                let linked = node.sub_canvas_id.is_some();
                let degrees = format!("← {incoming}   → {outgoing}");
                let link = if linked { "Subgraph ›" } else { "" };
                let link_width = painter.layout_no_wrap(link.to_owned(), foot_font.clone(), p.accent_soft).size().x;
                for (text, color, reserve) in [
                    (degrees.as_str(), p.fg_faint, link_width + 16.0),
                    (link, p.accent_soft, 0.0),
                ] {
                    if text.is_empty() { continue; }
                    let label = painter.layout_no_wrap(text.to_owned(), foot_font.clone(), color.gamma_multiply(alpha_mul));
                    if label.size().x + reserve <= right - inner.left() {
                        right -= label.size().x;
                        painter.galley(Pos2::new(right, inner.bottom() - foot_h), label, Color32::PLACEHOLDER);
                        right -= pad;
                    }
                }
                if right - inner.left() > 12.0 {
                    let meta = fitted_text(&painter, node.meta.as_deref().unwrap_or(&node.id), foot_font,
                        p.fg_dim.gamma_multiply(alpha_mul), right - inner.left(), 1);
                    painter.galley(Pos2::new(inner.left(), inner.bottom() - foot_h), meta, Color32::PLACEHOLDER);
                }
            }
            NodeKind::Group => {
                let pad = font_px(10.0, k, 4.0, 14.0);
                let members = self.descendants_of(&node.id).len();
                let txt = node
                    .subtitle
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map_or_else(
                        || {
                            if node.collapsed == Some(true) {
                                format!("{members} collapsed items")
                            } else {
                                format!("{members} items")
                            }
                        },
                        str::to_owned,
                    );
                painter.text(
                    Pos2::new(body_rect.left() + pad, body_rect.top() + pad),
                    Align2::LEFT_TOP,
                    txt,
                    Weight::Regular.font(font_px(11.0, k, 8.0, 13.0)),
                    p.fg_dim.gamma_multiply(alpha_mul),
                );
            }
            NodeKind::Ui => {
                let inner = body_rect.shrink(6.0);
                let mut child_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::top_down(egui::Align::Min)),
                );
                child_ui.set_clip_rect(clipped_body);
                let empty_map = serde_json::Map::new();
                // A Lua board on the infinite canvas has to look like the web UI's scaled
                // iframe: scale the widget type and spacing with the camera.
                let mut board_theme = self.theme.clone();
                let z = k.clamp(0.15, 2.0);
                board_theme.type_scale.body *= z;
                board_theme.type_scale.section *= z;
                board_theme.type_scale.status *= z;
                board_theme.type_scale.heading *= z;
                board_theme.type_scale.title *= z;
                board_theme.spacing.xs *= z;
                board_theme.spacing.sm *= z;
                board_theme.spacing.md *= z;
                board_theme.spacing.lg *= z;
                let acts = self.lua_registry.render_node(
                    node,
                    canvas.shared_rev.unwrap_or(0),
                    canvas.shared.as_ref().unwrap_or(&empty_map),
                    &mut child_ui,
                    &board_theme,
                );
                if !acts.is_empty() {
                    lua_actions.push((node.id.clone(), acts));
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn compute_highlight_set(&self, canvas: &canvas_core::Canvas) -> HighlightSet {
        let mut hot_nodes = HashSet::new();
        let mut hot_edges = HashSet::new();
        let by_id: HashMap<&str, &Node> =
            canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        if self.mode == CanvasMode::Board {
            if let Some(fid) = &self.focused_board
                && by_id.contains_key(fid.as_str())
            {
                hot_nodes.insert(fid.clone());
                for e in &canvas.edges {
                    let a = Self::resolve_endpoint(&e.from, &by_id);
                    let b = Self::resolve_endpoint(&e.to, &by_id);
                    if a == Some(fid.as_str()) || b == Some(fid.as_str()) {
                        hot_edges.insert(e.id.clone());
                    }
                }
                return HighlightSet {
                    active: true,
                    hot_nodes,
                    hot_edges,
                };
            }
            return HighlightSet {
                active: false,
                hot_nodes,
                hot_edges,
            };
        }

        if self.mode == CanvasMode::Diagram {
            if let Some(fid) = &self.flow_id
                && let Some(flow) = canvas.flows.as_deref().and_then(|fs| fs.iter().find(|f| f.id == *fid))
                && !flow.steps.is_empty()
            {
                let step = &flow.steps[self.flow_step.min(flow.steps.len() - 1)];
                if let Some(tid) = Self::resolve_endpoint(&step.node_id, &by_id) {
                    hot_nodes.insert(tid.to_owned());
                    if let Some(edge_ids) = &step.edges {
                        for eid in edge_ids {
                            hot_edges.insert(eid.clone());
                            if let Some(e) = canvas.edges.iter().find(|x| x.id == *eid) {
                                if let Some(a) = Self::resolve_endpoint(&e.from, &by_id) {
                                    hot_nodes.insert(a.to_owned());
                                }
                                if let Some(b) = Self::resolve_endpoint(&e.to, &by_id) {
                                    hot_nodes.insert(b.to_owned());
                                }
                            }
                        }
                    } else {
                        for e in &canvas.edges {
                            let a = Self::resolve_endpoint(&e.from, &by_id);
                            let b = Self::resolve_endpoint(&e.to, &by_id);
                            if a == Some(tid) || b == Some(tid) {
                                hot_edges.insert(e.id.clone());
                                if let Some(aa) = a {
                                    hot_nodes.insert(aa.to_owned());
                                }
                                if let Some(bb) = b {
                                    hot_nodes.insert(bb.to_owned());
                                }
                            }
                        }
                    }
                }
                return HighlightSet {
                    active: true,
                    hot_nodes,
                    hot_edges,
                };
            }

            if let Some(sel) = &self.selected_node
                && let Some(sel_node) = by_id.get(sel.as_str()).copied()
            {
                let mut member_ids = HashSet::from([sel.clone()]);
                if sel_node.kind == NodeKind::Group {
                    for d in self.descendants_of(&sel_node.id) {
                        member_ids.insert(d.id.clone());
                    }
                }
                for id in &member_ids {
                    hot_nodes.insert(id.clone());
                }
                let mut pid = sel_node.parent_id.as_deref();
                while let Some(p) = pid {
                    hot_nodes.insert(p.to_owned());
                    pid = by_id.get(p).and_then(|n| n.parent_id.as_deref());
                }
                for e in &canvas.edges {
                    let Some(a) = Self::resolve_endpoint(&e.from, &by_id) else {
                        continue;
                    };
                    let Some(b) = Self::resolve_endpoint(&e.to, &by_id) else {
                        continue;
                    };
                    if a == b {
                        continue;
                    }
                    if member_ids.contains(&e.from)
                        || member_ids.contains(&e.to)
                        || a == sel
                        || b == sel
                    {
                        hot_edges.insert(e.id.clone());
                        hot_nodes.insert(a.to_owned());
                        hot_nodes.insert(b.to_owned());
                    }
                }
                return HighlightSet {
                    active: true,
                    hot_nodes,
                    hot_edges,
                };
            }
        }

        HighlightSet {
            active: false,
            hot_nodes,
            hot_edges,
        }
    }

    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn draw_edges(
        &self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        canvas: &canvas_core::Canvas,
        hl: &HighlightSet,
        visible: &[&Node],
    ) {
        struct ResolvedEdge<'a> {
            id: &'a str,
            from_id: &'a str,
            to_id: &'a str,
            label: Option<&'a str>,
            hot: bool,
        }
        let p = self.theme.palette;
        let by_id: HashMap<&str, &Node> =
            canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        let mut pair_groups: HashMap<String, Vec<usize>> = HashMap::new();
        let mut resolved = Vec::new();
        for e in &canvas.edges {
            let Some(a) = Self::resolve_endpoint(&e.from, &by_id) else {
                continue;
            };
            let Some(b) = Self::resolve_endpoint(&e.to, &by_id) else {
                continue;
            };
            if a == b {
                continue;
            }
            let key = if a < b {
                format!("{a}|{b}")
            } else {
                format!("{b}|{a}")
            };
            let idx = resolved.len();
            resolved.push(ResolvedEdge {
                id: &e.id,
                from_id: a,
                to_id: b,
                label: e.label.as_deref(),
                hot: hl.hot_edges.contains(&e.id),
            });
            pair_groups.entry(key).or_default().push(idx);
        }

        let mut occupied: Vec<_> = visible.iter()
            .filter(|node| node.kind != NodeKind::Group)
            .map(|node| self.camera.rect_to_screen(Self::effective_rect(node)))
            .collect();
        let mut labels = Vec::new();
        for (r_idx, r) in resolved.iter().enumerate() {
            let Some(na) = by_id.get(r.from_id).copied() else {
                continue;
            };
            let Some(nb) = by_id.get(r.to_id).copied() else {
                continue;
            };
            let ra = Self::effective_rect(na);
            let rb = Self::effective_rect(nb);
            let key = if r.from_id < r.to_id {
                format!("{}|{}", r.from_id, r.to_id)
            } else {
                format!("{}|{}", r.to_id, r.from_id)
            };
            let siblings = pair_groups.get(&key).map_or(&[][..], Vec::as_slice);
            let sib_pos = siblings.iter().position(|&x| x == r_idx).unwrap_or(0);
            let dir_sign = if r.from_id < r.to_id { 1.0_f32 } else { -1.0_f32 };
            #[allow(clippy::cast_precision_loss)]
            let curve = if siblings.len() > 1 {
                (sib_pos as f32 - (siblings.len() - 1) as f32 * 0.5) * 56.0 * dir_sign
            } else {
                0.0
            };

            let pa = rect_border_point(ra, rb, curve * 0.35);
            let pb = rect_border_point(rb, ra, -curve * 0.35);
            let mid = Pos2::new(f32::midpoint(pa.x, pb.x), f32::midpoint(pa.y, pb.y));
            let v = pb - pa;
            let len = v.length().max(1.0);
            let n = Vec2::new(-v.y / len, v.x / len);
            let ctrl = mid + n * curve;

            let is_hot = hl.active && r.hot;
            let is_dim = hl.active && !is_hot;
            let color = if is_hot && self.mode == CanvasMode::Diagram {
                p.accent_soft
            } else if is_dim {
                with_alpha(p.border_strong, 0x45)
            } else {
                p.fg_faint
            };
            let stroke = Stroke::new(if is_hot { 1.8 } else { 1.2 }, color);

            let pts_screen: Vec<Pos2> = if curve.abs() > 0.5 {
                (0..=16)
                    .map(|i| {
                        #[allow(clippy::cast_precision_loss)]
                        let t = i as f32 / 16.0;
                        let u = 1.0 - t;
                        let wx = u * u * pa.x + 2.0 * u * t * ctrl.x + t * t * pb.x;
                        let wy = u * u * pa.y + 2.0 * u * t * ctrl.y + t * t * pb.y;
                        self.camera.to_screen(Pos2::new(wx, wy))
                    })
                    .collect()
            } else {
                vec![self.camera.to_screen(pa), self.camera.to_screen(pb)]
            };

            painter.add(egui::Shape::line(pts_screen.clone(), stroke));

            // Arrowhead
            if let (Some(&prev_pt), Some(&tip_pt)) =
                (pts_screen.get(pts_screen.len().saturating_sub(2)), pts_screen.last())
            {
                let d = (tip_pt - prev_pt).normalized();
                let perp = Vec2::new(-d.y, d.x);
                let sz = font_px(9.0, self.camera.k, 5.0, 12.0);
                let base = tip_pt - d * sz;
                painter.add(egui::Shape::convex_polygon(
                    vec![tip_pt, base + perp * (sz * 0.45), base - perp * (sz * 0.45)],
                    color,
                    Stroke::NONE,
                ));
            }

            if let Some(lbl) = r.label
                && !lbl.is_empty()
            {
                let text = painter.layout_no_wrap(
                    lbl.to_owned(),
                    Weight::Regular.font(font_px(10.5, self.camera.k, 8.0, 12.0)),
                    if is_dim { p.fg_faint } else { p.fg_dim },
                );
                // Try the middle first, then slide along the curve past intervening nodes.
                let size = text.size() + Vec2::new(6.0, 2.0);
                let mut best = None;
                let mut least = f32::INFINITY;
                for t in [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
                    let point = self.camera.to_screen(pa.lerp(ctrl, t).lerp(ctrl.lerp(pb, t), t));
                    for offset in [-size.y * 0.65, 0.0, size.y * 0.65] {
                        let rect = Rect::from_center_size(point + Vec2::new(0.0, offset), size);
                        let overlap = occupied.iter().map(|other| {
                            let hit = other.intersect(rect);
                            hit.width().max(0.0) * hit.height().max(0.0)
                        }).sum::<f32>();
                        if overlap < least {
                            least = overlap;
                            best = Some(rect);
                        }
                        if least == 0.0 { break; }
                    }
                    if least == 0.0 { break; }
                }
                if let Some(rect) = best {
                    occupied.push(rect);
                    labels.push((rect, text));
                }
            }

            // Click edge to delete in Link mode
            if self.linking
                && ui.is_enabled()
                && ui.input(|i| i.pointer.primary_clicked())
                && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && pts_screen.windows(2).any(|w| dist_to_segment(pos, w[0], w[1]) < 8.0)
            {
                self.client.send(BackendCommand::DeleteEdge {
                    edge_id: r.id.to_owned(),
                });
            }
        }
        for (rect, text) in labels {
            painter.rect_filled(rect, 3.0, p.bg);
            painter.galley(rect.center() - text.size() * 0.5, text, Color32::PLACEHOLDER);
        }
    }

    fn handle_node_click(&mut self, node_id: &str, alt: bool, connect: bool, now_secs: f64) {
        if self.linking || connect {
            if let Some(from) = self.link_from.take() {
                if from != node_id {
                    self.client.send(BackendCommand::ConnectNodes {
                        canvas_id: self.canvas_id.clone(),
                        from,
                        to: node_id.to_owned(),
                    });
                }
            } else {
                self.link_from = Some(node_id.to_owned());
            }
            return;
        }

        self.link_from = None;
        if self.canvas.as_ref().and_then(|c| c.node(node_id)).is_some_and(|n| n.kind == NodeKind::Box) {
            self.selected_node = Some(node_id.to_owned());
            self.report_viewer_focus();
            return;
        }
        if self.mode == CanvasMode::Board {
            self.focus_board(node_id, now_secs, true);
            return;
        }

        if self.mode == CanvasMode::Diagram
            && !alt
            && let Some(sub_id) = self
                .canvas
                .as_ref()
                .and_then(|c| c.nodes.iter().find(|n| n.id == node_id))
                .and_then(|n| n.sub_canvas_id.clone())
        {
            self.open_sub_canvas(&sub_id, Some(node_id.to_owned()));
            return;
        }

        self.selected_node = Some(node_id.to_owned());
        self.report_viewer_focus();
    }

    fn start_node_drag(
        &mut self,
        node: &Node,
        kind: CanvasDragKind,
        pointer_pos: Option<Pos2>,
    ) {
        let Some(pos) = pointer_pos else {
            return;
        };
        let start_world = self.camera.to_world(pos);
        let mut initial_moves = vec![NodeMove {
            id: node.id.clone(),
            x: Some(node.x),
            y: Some(node.y),
            w: Some(node.w),
            h: Some(node.h),
        }];
        if kind == CanvasDragKind::Move && node.kind == NodeKind::Group {
            for d in self.descendants_of(&node.id) {
                initial_moves.push(NodeMove {
                    id: d.id.clone(),
                    x: Some(d.x),
                    y: Some(d.y),
                    w: Some(d.w),
                    h: Some(d.h),
                });
            }
        }
        self.drag = Some(CanvasDrag {
            kind,
            node_id: node.id.clone(),
            start_world,
            initial_moves,
        });
    }

    fn resize_handle(&mut self, ui: &egui::Ui, painter: &egui::Painter, node: &Node, rect: Rect, alpha: f32) {
        if self.annotating || node.kind == NodeKind::Group && node.collapsed == Some(true) {
            return;
        }
        let size = 14.0_f32.min(rect.width() * 0.4).min(rect.height() * 0.4);
        let handle = Rect::from_min_max(rect.max - Vec2::splat(size), rect.max);
        let response = ui.interact(handle, egui::Id::unique(("node_resize", &node.id)), Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        }
        let color = self.theme.palette.fg_faint.gamma_multiply(0.6 * alpha);
        let step = font_px(5.0, self.camera.k, 3.0, 6.0).min(size / 3.0);
        let corner = rect.max - Vec2::splat(2.0);
        for off in [step, step * 2.0, step * 3.0] {
            painter.line_segment(
                [corner - Vec2::new(off, 1.0), corner - Vec2::new(1.0, off)],
                Stroke::new(1.0, color),
            );
        }
        if response.drag_started() {
            self.start_node_drag(node, CanvasDragKind::Resize, response.interact_pointer_pos());
        }
    }

    fn update_node_drag(&mut self, ui: &egui::Ui) {
        let Some(drag) = self.drag.clone() else {
            return;
        };
        let pointer = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
        if let Some(pos) = pointer {
            let cur_world = self.camera.to_world(pos);
            let dx = f64::from(cur_world.x - drag.start_world.x);
            let dy = f64::from(cur_world.y - drag.start_world.y);
            if let Some(c) = &mut self.canvas {
                match drag.kind {
                    CanvasDragKind::Move => {
                        for m in &drag.initial_moves {
                            if let Some(n) = c.nodes.iter_mut().find(|x| x.id == m.id) {
                                n.x = (m.x.unwrap_or(n.x) + dx).round();
                                n.y = (m.y.unwrap_or(n.y) + dy).round();
                            }
                        }
                    }
                    CanvasDragKind::Resize => {
                        if let Some(m) = drag.initial_moves.first()
                            && let Some(n) = c.nodes.iter_mut().find(|x| x.id == m.id)
                        {
                            let (w,h) = if n.kind == NodeKind::Box { (6.0,6.0) } else { (160.0,80.0) };
                            n.w = (m.w.unwrap_or(n.w) + dx).max(w).round();
                            n.h = (m.h.unwrap_or(n.h) + dy).max(h).round();
                        }
                    }
                }
            }
        }

        if !ui.input(|i| i.pointer.primary_down()) {
            let finished = self.drag.take();
            if let Some(d) = finished
                && let Some(c) = &self.canvas
            {
                let after: Vec<NodeMove> = d
                    .initial_moves
                    .iter()
                    .filter_map(|m| {
                        c.nodes.iter().find(|n| n.id == m.id).map(|n| NodeMove {
                            id: n.id.clone(),
                            x: Some(n.x),
                            y: Some(n.y),
                            w: Some(n.w),
                            h: Some(n.h),
                        })
                    })
                    .collect();
                if after != d.initial_moves {
                    self.history.push(
                        if d.kind == CanvasDragKind::Move {
                            "moving board"
                        } else {
                            "resizing board"
                        },
                        UndoOp::MoveNodes {
                            canvas_id: c.id.clone(),
                            before: d.initial_moves,
                            after: after.clone(),
                        },
                    );
                    self.client.send(BackendCommand::MoveNodes {
                        canvas_id: c.id.clone(),
                        moves: after,
                    });
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn render_annotations(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        canvas: &canvas_core::Canvas,
    ) {
        let mut pin_num = 0usize;
        let mut open_ann_id: Option<String> = None;

        for ann in canvas.annotations.as_deref().unwrap_or(&[]) {
            if ann.status == AnnotationStatus::Resolved {
                continue;
            }
            let origin = ann
                .node_id
                .as_deref()
                .and_then(|nid| canvas.nodes.iter().find(|n| n.id == nid))
                .map_or((ann.ax, ann.ay), |n| (n.x + ann.x, n.y + ann.y));
            let col = HexColor::parse_or(Some(&ann.color), self.theme.palette.err).color();
            let alpha = if ann.status == AnnotationStatus::Sent {
                0xA0
            } else {
                0xFF
            };
            let stroke_col = with_alpha(col, alpha);

            #[allow(clippy::cast_possible_truncation)]
            let w_origin = Pos2::new(origin.0 as f32, origin.1 as f32);
            let s_origin = self.camera.to_screen(w_origin);

            match ann.kind {
                AnnotationKind::Pin => {
                    pin_num += 1;
                    let r = Rect::from_center_size(s_origin, Vec2::splat(22.0));
                    painter.circle_filled(s_origin, 11.0, stroke_col);
                    painter.circle_stroke(
                        s_origin,
                        11.0,
                        Stroke::new(1.5, self.theme.palette.bg_deep),
                    );
                    painter.text(
                        s_origin,
                        Align2::CENTER_CENTER,
                        pin_num.to_string(),
                        Weight::Bold.font(11.0),
                        self.theme.palette.bg_deep,
                    );
                    if ui
                        .interact(r, egui::Id::unique(("ann_pin", &ann.id)), Sense::click())
                        .clicked()
                    {
                        open_ann_id = Some(ann.id.clone());
                    }
                }
                AnnotationKind::Text => {
                    let galley = painter.layout_no_wrap(
                        if ann.text.is_empty() {
                            "Label".to_owned()
                        } else {
                            ann.text.clone()
                        },
                        Weight::SemiBold.font(12.0),
                        stroke_col,
                    );
                    let r = Rect::from_min_size(s_origin, galley.size() + Vec2::new(10.0, 6.0));
                    painter.rect_filled(
                        r,
                        CornerRadius::same(3),
                        with_alpha(self.theme.palette.bg_deep, 0xD8),
                    );
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(3),
                        Stroke::new(1.0, stroke_col),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(r.min + Vec2::new(5.0, 3.0), galley, Color32::PLACEHOLDER);
                    if ui
                        .interact(r, egui::Id::unique(("ann_txt", &ann.id)), Sense::click())
                        .clicked()
                    {
                        open_ann_id = Some(ann.id.clone());
                    }
                }
                AnnotationKind::Stroke => {
                    let mut pts = Vec::with_capacity(ann.points.len() / 2);
                    for chunk in ann.points.as_chunks::<2>().0 {
                        #[allow(clippy::cast_possible_truncation)]
                        let wp = Pos2::new(
                            (origin.0 + chunk[0]) as f32,
                            (origin.1 + chunk[1]) as f32,
                        );
                        pts.push(self.camera.to_screen(wp));
                    }
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(pts, Stroke::new(2.5, stroke_col)));
                    }
                }
                AnnotationKind::Arrow => {
                    #[allow(clippy::cast_possible_truncation)]
                    let w_end = Pos2::new((origin.0 + ann.dx) as f32, (origin.1 + ann.dy) as f32);
                    let s_end = self.camera.to_screen(w_end);
                    paint_arrow(painter, s_origin, s_end, stroke_col, 2.5);
                }
                AnnotationKind::Rect => {
                    #[allow(clippy::cast_possible_truncation)]
                    let w_rect = Rect::from_min_size(
                        w_origin,
                        Vec2::new(ann.w as f32, ann.h as f32),
                    );
                    let sr = self.camera.rect_to_screen(w_rect);
                    painter.rect_filled(sr, 3.0, with_alpha(col, 0x22));
                    painter.rect_stroke(
                        sr,
                        3.0,
                        Stroke::new(2.0, stroke_col),
                        egui::StrokeKind::Inside,
                    );
                    let label = painter.layout_no_wrap(ann.text.clone(), Weight::SemiBold.font(12.0), stroke_col);
                    let r = Rect::from_min_size(sr.left_top() - Vec2::new(0.0, label.size().y + 6.0),
                        label.size() + Vec2::new(10.0, 6.0));
                    if !ann.text.is_empty() {
                        painter.rect_filled(r, 3.0, self.theme.palette.bg_deep);
                        painter.galley(r.min + Vec2::new(5.0, 3.0), label, stroke_col);
                    }
                    if self.annotating && ui.interact(sr.union(r), egui::Id::unique(("ann_rect",&ann.id)), Sense::click()).clicked() {
                        open_ann_id = Some(ann.id.clone());
                    }
                }
            }
        }

        // Draft preview
        if let Some(d) = &self.ann_draft {
            let col = HexColor::parse_or(Some(&self.ann_color), self.theme.palette.err).color();
            #[allow(clippy::cast_possible_truncation)]
            let s_start = self
                .camera
                .to_screen(Pos2::new(d.start.0 as f32, d.start.1 as f32));
            #[allow(clippy::cast_possible_truncation)]
            let s_end = self
                .camera
                .to_screen(Pos2::new(d.end.0 as f32, d.end.1 as f32));
            match d.kind {
                AnnTool::Stroke => {
                    let pts: Vec<Pos2> = d
                        .points
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| {
                            #[allow(clippy::cast_possible_truncation)]
                            self.camera.to_screen(Pos2::new(c[0] as f32, c[1] as f32))
                        })
                        .collect();
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(pts, Stroke::new(2.5, col)));
                    }
                }
                AnnTool::Arrow => paint_arrow(painter, s_start, s_end, col, 2.5),
                AnnTool::Rect => {
                    let sr = Rect::from_two_pos(s_start, s_end);
                    painter.rect_filled(sr, 3.0, with_alpha(col, 0x22));
                    painter.rect_stroke(sr, 3.0, Stroke::new(2.0, col), egui::StrokeKind::Inside);
                }
                AnnTool::Pin | AnnTool::Text => {}
            }
        }

        if let Some(aid) = open_ann_id {
            self.open_annot_modal(&aid);
        }
    }

    pub(super) fn handle_annotation_input(&mut self, ui: &egui::Ui, bg_resp: &egui::Response) {
        let Some(pos) = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
        else {
            return;
        };
        let w = self.camera.to_world(pos);
        let wx = f64::from(w.x);
        let wy = f64::from(w.y);

        if self.ann_draft.is_none()
            && (bg_resp.drag_started() || bg_resp.clicked())
        {
            let start = ui.input(|i| i.pointer.press_origin()).map_or(w, |p| self.camera.to_world(p));
            let (wx, wy) = (f64::from(start.x), f64::from(start.y));
            let hit = self.visible_nodes().into_iter().rev().find(|n| {
                self.mode != CanvasMode::Uml && n.kind != NodeKind::Group && Self::effective_rect(n).contains(start)
            });
            let (node_id, origin) = match hit {
                Some(n) => (Some(n.id.clone()), (n.x, n.y)),
                None => (None, (0.0, 0.0)),
            };
            if matches!(self.ann_tool, AnnTool::Pin | AnnTool::Text) {
                self.finish_annotation(AnnotDraft {
                    kind: self.ann_tool,
                    node_id,
                    origin,
                    start: (wx, wy),
                    end: (wx, wy),
                    points: Vec::new(),
                });
                return;
            }
            self.ann_draft = Some(AnnotDraft {
                kind: self.ann_tool,
                node_id,
                origin,
                start: (wx, wy),
                end: (wx, wy),
                points: vec![wx, wy],
            });
        }

        if let Some(d) = &mut self.ann_draft {
            d.end = (wx, wy);
            if d.kind == AnnTool::Stroke {
                let last_x = d.points.get(d.points.len().saturating_sub(2)).copied().unwrap_or(wx);
                let last_y = d.points.last().copied().unwrap_or(wy);
                if (wx - last_x).hypot(wy - last_y) >= 2.0 {
                    d.points.push(wx);
                    d.points.push(wy);
                }
            }
            if !ui.input(|i| i.pointer.primary_down())
                && let Some(finished) = self.ann_draft.take()
            {
                self.finish_annotation(finished);
            }
        }
    }

    #[allow(clippy::many_single_char_names)]
    fn finish_annotation(&mut self, d: AnnotDraft) {
        let rel_x = (d.start.0 - d.origin.0).round();
        let rel_y = (d.start.1 - d.origin.1).round();
        let ax = d.start.0.round();
        let ay = d.start.1.round();
        let mut body = match d.kind {
            AnnTool::Pin => json!({ "kind": "pin", "text": "", "x": rel_x, "y": rel_y, "ax": ax, "ay": ay }),
            AnnTool::Text => json!({ "kind": "text", "text": "", "x": rel_x, "y": rel_y, "ax": ax, "ay": ay }),
            AnnTool::Stroke => {
                if d.points.len() < 4 {
                    return;
                }
                let rel_pts: Vec<f64> = d
                    .points
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|c| [(c[0] - d.origin.0).round(), (c[1] - d.origin.1).round()])
                    .collect();
                json!({ "kind": "stroke", "x": rel_x, "y": rel_y, "ax": ax, "ay": ay, "points": rel_pts })
            }
            AnnTool::Arrow => {
                let dx = (d.end.0 - d.start.0).round();
                let dy = (d.end.1 - d.start.1).round();
                if dx.hypot(dy) * f64::from(self.camera.k) < 6.0 {
                    return;
                }
                json!({ "kind": "arrow", "x": rel_x, "y": rel_y, "ax": ax, "ay": ay, "dx": dx, "dy": dy })
            }
            AnnTool::Rect => {
                let w = (d.end.0 - d.start.0).abs().round();
                let h = (d.end.1 - d.start.1).abs().round();
                if w.min(h) * f64::from(self.camera.k) < 6.0 {
                    return;
                }
                let x = d.start.0.min(d.end.0).round();
                let y = d.start.1.min(d.end.1).round();
                json!({
                    "kind": "rect",
                    "x": x - d.origin.0,
                    "y": y - d.origin.1,
                    "ax": x,
                    "ay": y,
                    "w": w,
                    "h": h
                })
            }
        };
        if let Some(nid) = d.node_id {
            body["nodeId"] = json!(nid);
        }
        body["color"] = json!(self.ann_color);
        let open_editor_after = matches!(d.kind, AnnTool::Pin | AnnTool::Text | AnnTool::Rect);
        self.client.send(BackendCommand::CreateAnnotation {
            canvas_id: self.canvas_id.clone(),
            body,
            open_editor_after,
        });
    }
}

fn rect_border_point(a: Rect, b: Rect, curve_bias: f32) -> Pos2 {
    let ac = a.center();
    let bc = b.center();
    let mut dx = bc.x - ac.x;
    let mut dy = bc.y - ac.y;
    if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
        return ac;
    }
    if curve_bias.abs() > 1e-4 {
        let len = dx.hypot(dy).max(1.0);
        dx += (-dy / len) * curve_bias;
        dy += (dx / len) * curve_bias;
    }
    let tx = if dx.abs() > 1e-4 {
        (a.width() * 0.5) / dx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dy.abs() > 1e-4 {
        (a.height() * 0.5) / dy.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    Pos2::new(ac.x + dx * t, ac.y + dy * t)
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-4 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = a + ab * t;
    (p - proj).length()
}

fn paint_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32, width: f32) {
    let v = to - from;
    let len = v.length();
    if len < 1.0 {
        return;
    }
    let dir = v / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let hs = 11.0;
    let hw = 5.0;
    let base = to - dir * hs;
    painter.line_segment([from, base], Stroke::new(width, color));
    painter.add(egui::Shape::convex_polygon(
        vec![to, base + perp * hw, base - perp * hw],
        color,
        Stroke::NONE,
    ));
}
