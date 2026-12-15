//! Interactive UML diagram renderer (Classes, State Machines, and Sequences).

use std::collections::HashMap;

use aether_components::{Weight, with_alpha};
use canvas_core::{
    UmlClass, UmlClassKind, UmlFragmentKind, UmlMessageKind, UmlModel, UmlMove, UmlRelationKind,
    UmlState,
};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

use crate::app_view::CanvasAppView;
use crate::client::BackendCommand;
use crate::state::{UmlDrag, UmlSelection, UmlView, UndoOp};
use crate::views::font_px;

const CHAR_W: f32 = 7.35;
const UML_ROW: f32 = 18.0;
const SEQ_LW: f32 = 150.0;
const SEQ_GAP: f32 = 60.0;
const SEQ_HEAD: f32 = 42.0;
const SEQ_ROW: f32 = 46.0;
const SEQ_TOP: f32 = 78.0;

impl CanvasAppView {
    pub(crate) fn uml_view_tabs(&self) -> Vec<(UmlView, String)> {
        let Some(m) = self.canvas.as_ref().and_then(|c| c.uml.as_ref()) else {
            return vec![(UmlView::Classes, "Classes (0)".to_owned())];
        };
        let mut views = vec![(UmlView::Classes, format!("Classes ({})", m.classes.len()))];
        let mut machines: Vec<String> = Vec::new();
        for s in &m.states {
            let key = s.class_id.clone().unwrap_or_default();
            if !machines.contains(&key) {
                machines.push(key);
            }
        }
        for cid in machines {
            let count = m
                .states
                .iter()
                .filter(|s| s.class_id.as_deref().unwrap_or("") == cid)
                .count();
            let cls_name = m
                .classes
                .iter()
                .find(|cl| cl.id == cid)
                .map(|cl| cl.name.as_str());
            let label = cls_name.map_or_else(
                || format!("States ({count})"),
                |name| format!("States · {name} ({count})"),
            );
            views.push((UmlView::States { class_id: cid }, label));
        }
        for q in &m.sequences {
            views.push((
                UmlView::Sequence { id: q.id.clone() },
                format!("Sequence · {} ({})", q.name, q.messages.len()),
            ));
        }
        views
    }

    pub(crate) fn uml_visible_boxes(&self) -> Vec<Rect> {
        let Some(m) = self.canvas.as_ref().and_then(|c| c.uml.as_ref()) else {
            return Vec::new();
        };
        match &self.uml_view {
            UmlView::Classes => m.classes.iter().map(|cl| class_box(cl).rect).collect(),
            UmlView::States { class_id } => m
                .states
                .iter()
                .filter(|s| s.class_id.as_deref().unwrap_or("") == class_id)
                .map(|s| state_box(s).rect)
                .collect(),
            UmlView::Sequence { id } => m
                .sequences
                .iter()
                .find(|q| q.id == *id)
                .map(|q| {
                    #[allow(clippy::cast_precision_loss)]
                    let w = (q.lifelines.len().max(1) as f32) * (SEQ_LW + SEQ_GAP) - SEQ_GAP;
                    #[allow(clippy::cast_precision_loss)]
                    let h = SEQ_TOP + q.messages.len() as f32 * SEQ_ROW + 20.0;
                    Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))
                })
                .into_iter()
                .collect(),
        }
    }

    pub(crate) fn render_uml_canvas(&mut self, ui: &mut egui::Ui, _now_secs: f64) {
        let p = self.theme.palette;
        let canvas_rect = ui.available_rect_before_wrap();
        let painter = ui.painter().with_clip_rect(canvas_rect);
        painter.rect_filled(canvas_rect, 0.0, p.bg);

        let bg_resp = ui.interact(
            canvas_rect,
            egui::Id::unique(("uml_bg", &self.canvas_id)),
            Sense::click_and_drag(),
        );
        if bg_resp.hovered() {
            let zoom_delta = ui.input(egui::InputState::zoom_delta);
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            let hover_pos = ui.input(|i| i.pointer.hover_pos()).unwrap_or(canvas_rect.center());
            if (zoom_delta - 1.0).abs() > 0.001 {
                self.camera.zoom_at(hover_pos, zoom_delta);
            } else if scroll.y.abs() > 0.1 && ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                self.camera
                    .zoom_at(hover_pos, (1.0 + scroll.y * 0.0025).clamp(0.5, 2.0));
            } else if scroll.length_sq() > 0.1 {
                self.camera.pan_by(scroll);
            }
        }
        if bg_resp.dragged() && self.uml_drag.is_none() && !self.annotating {
            self.camera.pan_by(bg_resp.drag_delta());
        }
        if bg_resp.clicked() && self.uml_drag.is_none() {
            self.uml_sel = None;
        }

        let Some(canvas) = self.canvas.clone() else {
            return;
        };
        let empty_uml = UmlModel::default();
        let m = canvas.uml.as_ref().unwrap_or(&empty_uml);
        if m.classes.is_empty() && m.states.is_empty() && m.sequences.is_empty() {
            aether_components::centered_hint(
                ui,
                &self.theme,
                canvas_rect,
                "Empty UML model — ask your agent to model classes, state machines, or sequences with uml_* tools.",
            );
        } else {
            match self.uml_view.clone() {
                UmlView::Classes => self.draw_uml_classes(ui, &painter, m),
                UmlView::States { class_id } => self.draw_uml_states(ui, &painter, m, &class_id),
                UmlView::Sequence { id } => self.draw_uml_sequence(ui, &painter, m, &id),
            }
        }

        self.update_uml_drag(ui);
        if self.annotating {
            let overlay = ui.interact(canvas_rect, egui::Id::unique("uml_annotation"), Sense::click_and_drag());
            self.handle_annotation_input(ui, &overlay);
        }
        self.render_annotations(ui, &painter, &canvas);
    }

    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn draw_uml_classes(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, m: &UmlModel) {
        let p = self.theme.palette;
        let k = self.camera.k;
        let boxes: HashMap<&str, ClassLayout> =
            m.classes.iter().map(|c| (c.id.as_str(), class_box(c))).collect();

        // Relations first
        for rel in &m.relations {
            let Some(a) = boxes.get(rel.from.as_str()) else {
                continue;
            };
            let Some(b) = boxes.get(rel.to.as_str()) else {
                continue;
            };
            let dashed = matches!(
                rel.kind,
                UmlRelationKind::Dependency | UmlRelationKind::Realization
            );
            let selected = self
                .uml_sel
                .as_ref()
                .is_some_and(|s| s.kind == "relation" && s.id == rel.id);
            let col = if selected { p.accent_hi } else { p.fg_dim };

            if rel.from == rel.to {
                let sx = a.rect.right() - 36.0;
                let sy = a.rect.top();
                let ex = a.rect.right();
                let ey = a.rect.top() + 30.0;
                let ox = a.rect.right() + 40.0;
                let oy = a.rect.top() - 40.0;
                let pts = [
                    self.camera.to_screen(Pos2::new(sx, sy)),
                    self.camera.to_screen(Pos2::new(sx, oy)),
                    self.camera.to_screen(Pos2::new(ox, oy)),
                    self.camera.to_screen(Pos2::new(ox, ey)),
                    self.camera.to_screen(Pos2::new(ex, ey)),
                ];
                for seg in pts.windows(2) {
                    draw_maybe_dashed(painter, seg[0], seg[1], col, dashed);
                }
                if let Some(name) = &rel.name {
                    painter.text(
                        self.camera
                            .to_screen(Pos2::new(ox + 6.0, f32::midpoint(oy, ey))),
                        Align2::LEFT_CENTER,
                        name,
                        Weight::Regular.font(font_px(10.5, k, 8.0, 12.0)),
                        p.fg_dim,
                    );
                }
                if let Some(mult) = &rel.from_mult {
                    painter.text(
                        self.camera.to_screen(Pos2::new(sx - 6.0, sy - 22.0)),
                        Align2::RIGHT_CENTER,
                        mult,
                        Weight::Regular.font(font_px(10.5, k, 8.0, 12.0)),
                        p.fg_dim,
                    );
                }
                if let Some(mult) = &rel.to_mult {
                    painter.text(
                        self.camera.to_screen(Pos2::new(ex + 18.0, ey + 16.0)),
                        Align2::CENTER_CENTER,
                        mult,
                        Weight::Regular.font(font_px(10.5, k, 8.0, 12.0)),
                        p.fg_dim,
                    );
                }
            } else {
                let pa = edge_pt(a.rect, b.rect);
                let pb = edge_pt(b.rect, a.rect);
                let sa = self.camera.to_screen(pa);
                let sb = self.camera.to_screen(pb);
                draw_maybe_dashed(painter, sa, sb, col, dashed);

                let ang = (sb.y - sa.y).atan2(sb.x - sa.x);
                match rel.kind {
                    UmlRelationKind::Inheritance | UmlRelationKind::Realization => {
                        draw_uml_triangle(painter, sb, ang, p.bg, col);
                    }
                    UmlRelationKind::Dependency => draw_open_arrow(painter, sb, ang, col),
                    UmlRelationKind::Composition => {
                        draw_uml_diamond(painter, sa, ang + std::f32::consts::PI, col, col);
                    }
                    UmlRelationKind::Aggregation => {
                        draw_uml_diamond(painter, sa, ang + std::f32::consts::PI, p.bg, col);
                    }
                    UmlRelationKind::Association => {}
                }
                let label_font = Weight::Regular.font(font_px(10.5, k, 8.0, 12.0));
                let nx = -ang.sin();
                let ny = ang.cos();
                if let Some(name) = &rel.name {
                    painter.text(
                        Pos2::new(
                            f32::midpoint(sa.x, sb.x) + nx * 11.0,
                            f32::midpoint(sa.y, sb.y) + ny * 11.0,
                        ),
                        Align2::CENTER_CENTER,
                        name,
                        label_font.clone(),
                        p.fg_dim,
                    );
                }
                if let Some(mult) = &rel.from_mult {
                    painter.text(
                        Pos2::new(
                            sa.x + nx * 14.0 + ang.cos() * 16.0,
                            sa.y + ny * 14.0 + ang.sin() * 16.0,
                        ),
                        Align2::CENTER_CENTER,
                        mult,
                        label_font.clone(),
                        p.fg_dim,
                    );
                }
                if let Some(mult) = &rel.to_mult {
                    painter.text(
                        Pos2::new(
                            sb.x + nx * 14.0 - ang.cos() * 16.0,
                            sb.y + ny * 14.0 - ang.sin() * 16.0,
                        ),
                        Align2::CENTER_CENTER,
                        mult,
                        label_font,
                        p.fg_dim,
                    );
                }
            }
        }

        // Class boxes
        for cls in &m.classes {
            let b = &boxes[cls.id.as_str()];
            let sr = self.camera.rect_to_screen(b.rect);
            let selected = self
                .uml_sel
                .as_ref()
                .is_some_and(|s| s.kind == "class" && s.id == cls.id);

            painter.rect_filled(sr, CornerRadius::same(4), p.panel);
            painter.rect_stroke(
                sr,
                CornerRadius::same(4),
                Stroke::new(if selected { 1.8 } else { 1.0 }, if selected { p.accent_hi } else { p.border_strong }),
                egui::StrokeKind::Inside,
            );
            let hdr = Rect::from_min_size(sr.min, Vec2::new(sr.width(), b.head_h * k));
            painter.rect_filled(
                hdr,
                CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: 0,
                    se: 0,
                },
                p.surface,
            );
            painter.line_segment(
                [Pos2::new(hdr.left(), hdr.bottom()), Pos2::new(hdr.right(), hdr.bottom())],
                Stroke::new(1.0, p.border),
            );

            if !b.stereo.is_empty() {
                painter.text(
                    Pos2::new(hdr.center().x, hdr.top() + 10.0 * k),
                    Align2::CENTER_CENTER,
                    &b.stereo,
                    Weight::Regular.font(font_px(10.0, k, 7.5, 11.5)),
                    p.accent_soft,
                );
            }
            let name_y = if b.stereo.is_empty() {
                hdr.center().y
            } else {
                hdr.top() + 28.0 * k
            };
            painter.text(
                Pos2::new(hdr.center().x, name_y),
                Align2::CENTER_CENTER,
                &cls.name,
                Weight::SemiBold.font(font_px(12.5, k, 8.5, 14.5)),
                p.fg_bright,
            );

            let mut y = hdr.bottom() + 8.0 * k;
            let row_h = UML_ROW * k;
            let font = Weight::Regular.font(font_px(11.0, k, 8.0, 12.5));
            for attr in &b.attrs {
                painter.text(
                    Pos2::new(sr.left() + 10.0 * k, y),
                    Align2::LEFT_TOP,
                    attr,
                    font.clone(),
                    p.fg,
                );
                y += row_h;
            }
            if !b.attrs.is_empty() && !b.ops.is_empty() {
                let sep_y = y + 2.0 * k;
                painter.line_segment(
                    [Pos2::new(sr.left(), sep_y), Pos2::new(sr.right(), sep_y)],
                    Stroke::new(1.0, p.border),
                );
                y += 8.0 * k;
            }
            for op in &b.ops {
                painter.text(
                    Pos2::new(sr.left() + 10.0 * k, y),
                    Align2::LEFT_TOP,
                    op,
                    font.clone(),
                    p.fg_dim,
                );
                y += row_h;
            }

            let resp = ui.interact(
                sr,
                egui::Id::unique(("uml_class", &cls.id)),
                Sense::click_and_drag(),
            );
            if resp.clicked() {
                self.uml_sel = Some(UmlSelection {
                    kind: "class".to_owned(),
                    id: cls.id.clone(),
                });
            }
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.uml_drag = Some(UmlDrag {
                    kind: "class",
                    id: cls.id.clone(),
                    start_world: self.camera.to_world(pos),
                    start_pos: (cls.x, cls.y),
                    initial_moves: vec![UmlMove {
                        kind: "class".to_owned(),
                        id: cls.id.clone(),
                        x: Some(cls.x),
                        y: Some(cls.y),
                    }],
                });
            }
        }
    }

    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn draw_uml_states(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        m: &UmlModel,
        class_id: &str,
    ) {
        let p = self.theme.palette;
        let k = self.camera.k;
        let states: Vec<&UmlState> = m
            .states
            .iter()
            .filter(|s| s.class_id.as_deref().unwrap_or("") == class_id)
            .collect();
        let boxes: HashMap<&str, StateLayout> =
            states.iter().map(|s| (s.id.as_str(), state_box(s))).collect();

        for t in &m.transitions {
            let Some(a) = boxes.get(t.from.as_str()) else {
                continue;
            };
            let Some(b) = boxes.get(t.to.as_str()) else {
                continue;
            };
            let pa = edge_pt(a.rect, b.rect);
            let pb = edge_pt(b.rect, a.rect);
            let sa = self.camera.to_screen(pa);
            let sb = self.camera.to_screen(pb);
            painter.line_segment([sa, sb], Stroke::new(1.3, p.fg_dim));
            let ang = (sb.y - sa.y).atan2(sb.x - sa.x);
            draw_open_arrow(painter, sb, ang, p.fg_dim);
            let mut parts = Vec::new();
            if let Some(ev) = &t.event {
                parts.push(ev.clone());
            }
            if let Some(g) = &t.guard {
                parts.push(format!("[{g}]"));
            }
            if let Some(act) = &t.action {
                parts.push(format!("/ {act}"));
            }
            if !parts.is_empty() {
                painter.text(
                    Pos2::new(
                        f32::midpoint(sa.x, sb.x),
                        f32::midpoint(sa.y, sb.y) - 8.0,
                    ),
                    Align2::CENTER_BOTTOM,
                    parts.join(" "),
                    Weight::Regular.font(font_px(10.5, k, 8.0, 12.0)),
                    p.fg_dim,
                );
            }
        }

        for st in states {
            let b = &boxes[st.id.as_str()];
            let sr = self.camera.rect_to_screen(b.rect);
            let selected = self
                .uml_sel
                .as_ref()
                .is_some_and(|s| s.kind == "state" && s.id == st.id);
            painter.rect_filled(sr, CornerRadius::same(10), p.panel);
            painter.rect_stroke(
                sr,
                CornerRadius::same(10),
                Stroke::new(if selected { 1.8 } else { 1.0 }, if selected { p.accent_hi } else { p.border_strong }),
                egui::StrokeKind::Inside,
            );
            painter.text(
                Pos2::new(sr.center().x, sr.top() + 14.0 * k),
                Align2::CENTER_CENTER,
                &st.name,
                Weight::SemiBold.font(font_px(12.0, k, 8.5, 14.0)),
                p.fg_bright,
            );
            let mut y = sr.top() + 30.0 * k;
            for act in &b.actions {
                painter.text(
                    Pos2::new(sr.left() + 10.0 * k, y),
                    Align2::LEFT_TOP,
                    act,
                    Weight::Regular.font(font_px(10.5, k, 8.0, 12.0)),
                    p.fg_dim,
                );
                y += 16.0 * k;
            }
            if st.initial {
                let dot = self
                    .camera
                    .to_screen(Pos2::new(b.rect.left() - 40.0, b.rect.center().y));
                painter.circle_filled(dot, 7.0 * k, p.fg_bright);
                painter.line_segment(
                    [dot, Pos2::new(sr.left(), sr.center().y)],
                    Stroke::new(1.3, p.fg_dim),
                );
            }
            if st.r#final {
                let dot = self
                    .camera
                    .to_screen(Pos2::new(b.rect.right() + 40.0, b.rect.center().y));
                painter.line_segment(
                    [Pos2::new(sr.right(), sr.center().y), dot],
                    Stroke::new(1.3, p.fg_dim),
                );
                painter.circle_stroke(dot, 9.0 * k, Stroke::new(1.5, p.fg_bright));
                painter.circle_filled(dot, 4.5 * k, p.fg_bright);
            }

            let resp = ui.interact(
                sr,
                egui::Id::unique(("uml_state", &st.id)),
                Sense::click_and_drag(),
            );
            if resp.clicked() {
                self.uml_sel = Some(UmlSelection {
                    kind: "state".to_owned(),
                    id: st.id.clone(),
                });
            }
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.uml_drag = Some(UmlDrag {
                    kind: "state",
                    id: st.id.clone(),
                    start_world: self.camera.to_world(pos),
                    start_pos: (st.x, st.y),
                    initial_moves: vec![UmlMove {
                        kind: "state".to_owned(),
                        id: st.id.clone(),
                        x: Some(st.x),
                        y: Some(st.y),
                    }],
                });
            }
        }
    }

    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn draw_uml_sequence(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        m: &UmlModel,
        seq_id: &str,
    ) {
        let Some(q) = m.sequences.iter().find(|x| x.id == seq_id) else {
            return;
        };
        let p = self.theme.palette;
        let k = self.camera.k;
        #[allow(clippy::cast_precision_loss)]
        let total_w = (q.lifelines.len().max(1) as f32) * (SEQ_LW + SEQ_GAP) - SEQ_GAP;
        #[allow(clippy::cast_precision_loss)]
        let total_h = SEQ_TOP + q.messages.len() as f32 * SEQ_ROW + 20.0;

        let cx_of = |id: &str| -> f32 {
            let idx = q.lifelines.iter().position(|l| l.id == id).unwrap_or(0);
            #[allow(clippy::cast_precision_loss)]
            {
                idx as f32 * (SEQ_LW + SEQ_GAP) + SEQ_LW * 0.5
            }
        };

        for frag in &q.fragments {
            #[allow(clippy::cast_precision_loss)]
            let y0 = SEQ_TOP + frag.from as f32 * SEQ_ROW - 24.0;
            #[allow(clippy::cast_precision_loss)]
            let y1 = SEQ_TOP + (frag.to + 1) as f32 * SEQ_ROW - 6.0;
            let wr = Rect::from_min_max(Pos2::new(-16.0, y0), Pos2::new(total_w + 16.0, y1));
            let sr = self.camera.rect_to_screen(wr);
            painter.rect_stroke(
                sr,
                4.0,
                Stroke::new(1.0, p.accent_border),
                egui::StrokeKind::Inside,
            );
            let tag = match frag.kind {
                UmlFragmentKind::Alt => "alt",
                UmlFragmentKind::Loop => "loop",
                UmlFragmentKind::Opt => "opt",
                UmlFragmentKind::Par => "par",
            };
            painter.text(
                sr.min + Vec2::new(8.0, 4.0),
                Align2::LEFT_TOP,
                format!("{tag} [{}]", frag.guard),
                Weight::Medium.font(font_px(10.5, k, 8.0, 12.0)),
                p.accent_soft,
            );
        }

        for life in &q.lifelines {
            let cx = cx_of(&life.id);
            let head = Rect::from_min_size(
                Pos2::new(cx - SEQ_LW * 0.5, 0.0),
                Vec2::new(SEQ_LW, SEQ_HEAD),
            );
            let sr = self.camera.rect_to_screen(head);
            painter.rect_filled(sr, 4.0, p.surface);
            painter.rect_stroke(sr, 4.0, Stroke::new(1.0, p.border_strong), egui::StrokeKind::Inside);
            painter.text(
                sr.center(),
                Align2::CENTER_CENTER,
                &life.name,
                Weight::SemiBold.font(font_px(12.0, k, 8.5, 14.0)),
                p.fg_bright,
            );
            let line_top = self.camera.to_screen(Pos2::new(cx, SEQ_HEAD));
            let line_bot = self.camera.to_screen(Pos2::new(cx, total_h));
            draw_maybe_dashed(painter, line_top, line_bot, p.border_strong, true);
            if ui
                .interact(sr, egui::Id::unique(("uml_life", &life.id)), Sense::click())
                .clicked()
            {
                self.uml_sel = Some(UmlSelection {
                    kind: "lifeline".to_owned(),
                    id: life.id.clone(),
                });
            }
        }

        for (i, msg) in q.messages.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = SEQ_TOP + i as f32 * SEQ_ROW;
            let x1 = cx_of(&msg.from);
            let x2 = cx_of(&msg.to);
            let dashed = msg.kind == UmlMessageKind::Return;
            if msg.from == msg.to {
                let p0 = self.camera.to_screen(Pos2::new(x1, y));
                let p1 = self.camera.to_screen(Pos2::new(x1 + 30.0, y));
                let p2 = self.camera.to_screen(Pos2::new(x1 + 30.0, y + 18.0));
                let p3 = self.camera.to_screen(Pos2::new(x1, y + 18.0));
                draw_maybe_dashed(painter, p0, p1, p.fg, dashed);
                draw_maybe_dashed(painter, p1, p2, p.fg, dashed);
                draw_maybe_dashed(painter, p2, p3, p.fg, dashed);
                draw_open_arrow(painter, p3, std::f32::consts::PI, p.fg);
                painter.text(
                    p1 + Vec2::new(6.0, 0.0),
                    Align2::LEFT_CENTER,
                    &msg.name,
                    Weight::Regular.font(font_px(11.0, k, 8.0, 12.5)),
                    p.fg,
                );
            } else {
                let sa = self.camera.to_screen(Pos2::new(x1, y));
                let sb = self.camera.to_screen(Pos2::new(x2, y));
                draw_maybe_dashed(painter, sa, sb, p.fg, dashed);
                if msg.kind != UmlMessageKind::Async {
                    let ang = if x2 > x1 { 0.0 } else { std::f32::consts::PI };
                    draw_open_arrow(painter, sb, ang, p.fg);
                }
                painter.text(
                    Pos2::new(f32::midpoint(sa.x, sb.x), sa.y - 6.0),
                    Align2::CENTER_BOTTOM,
                    &msg.name,
                    Weight::Regular.font(font_px(11.0, k, 8.0, 12.5)),
                    p.fg,
                );
            }
        }
    }

    fn update_uml_drag(&mut self, ui: &egui::Ui) {
        let Some(drag) = self.uml_drag.clone() else {
            return;
        };
        let pointer = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
        if let Some(pos) = pointer {
            let cur = self.camera.to_world(pos);
            let dx = f64::from(cur.x - drag.start_world.x);
            let dy = f64::from(cur.y - drag.start_world.y);
            if let Some(c) = &mut self.canvas
                && let Some(uml) = &mut c.uml
            {
                if drag.kind == "class" {
                    if let Some(cl) = uml.classes.iter_mut().find(|x| x.id == drag.id) {
                        cl.x = (drag.start_pos.0 + dx).round();
                        cl.y = (drag.start_pos.1 + dy).round();
                    }
                } else if let Some(st) = uml.states.iter_mut().find(|x| x.id == drag.id) {
                    st.x = (drag.start_pos.0 + dx).round();
                    st.y = (drag.start_pos.1 + dy).round();
                }
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            let finished = self.uml_drag.take();
            if let Some(d) = finished
                && let Some(c) = &self.canvas
                && let Some(uml) = c.uml.as_ref()
            {
                let pos_now = if d.kind == "class" {
                    uml.classes
                        .iter()
                        .find(|x| x.id == d.id)
                        .map(|x| (x.x, x.y))
                } else {
                    uml.states
                        .iter()
                        .find(|x| x.id == d.id)
                        .map(|x| (x.x, x.y))
                };
                if let Some((nx, ny)) = pos_now {
                    let after = vec![UmlMove {
                        kind: d.kind.to_owned(),
                        id: d.id.clone(),
                        x: Some(nx),
                        y: Some(ny),
                    }];
                    if after != d.initial_moves {
                        self.history.push(
                            "moving UML element",
                            UndoOp::MoveUml {
                                canvas_id: c.id.clone(),
                                before: d.initial_moves,
                                after: after.clone(),
                            },
                        );
                        self.client.send(BackendCommand::MoveUml {
                            canvas_id: c.id.clone(),
                            moves: after,
                        });
                    }
                }
            }
        }
    }
}

struct ClassLayout {
    rect: Rect,
    stereo: String,
    attrs: Vec<String>,
    ops: Vec<String>,
    head_h: f32,
}

fn class_box(c: &UmlClass) -> ClassLayout {
    let attrs: Vec<String> = c
        .attributes
        .iter()
        .map(|a| {
            format!(
                "{}{} {}{}: {}",
                a.visibility,
                if a.is_static { " static" } else { "" },
                a.name,
                if a.optional == Some(true) { "?" } else { "" },
                a.r#type
            )
        })
        .collect();
    let ops: Vec<String> = if c.kind == UmlClassKind::Enum {
        c.values.clone()
    } else {
        c.operations
            .iter()
            .map(|o| {
                let ps: Vec<String> = o
                    .params
                    .iter()
                    .map(|p| {
                        format!(
                            "{}{}: {}",
                            p.name,
                            if p.optional == Some(true) { "?" } else { "" },
                            p.r#type
                        )
                    })
                    .collect();
                format!("{} {}({}): {}", o.visibility, o.name, ps.join(", "), o.returns)
            })
            .collect()
    };
    let stereo = if let Some(s) = &c.stereotype {
        format!("«{s}»")
    } else if c.kind != UmlClassKind::Class {
        format!("«{:?}»", c.kind).to_ascii_lowercase()
    } else {
        String::new()
    };
    let longest = [c.name.len(), stereo.len()]
        .into_iter()
        .chain(attrs.iter().map(String::len))
        .chain(ops.iter().map(String::len))
        .max()
        .unwrap_or(0);
    let head_h = if stereo.is_empty() { 34.0 } else { 46.0 };
    #[allow(clippy::cast_precision_loss)]
    let h = head_h
        + if attrs.is_empty() {
            0.0
        } else {
            8.0 + attrs.len() as f32 * UML_ROW
        }
        + if ops.is_empty() {
            0.0
        } else {
            8.0 + ops.len() as f32 * UML_ROW
        }
        + 8.0;
    #[allow(clippy::cast_precision_loss)]
    let w = (longest as f32 * CHAR_W + 28.0).max(170.0);
    #[allow(clippy::cast_possible_truncation)]
    let rect = Rect::from_min_size(Pos2::new(c.x as f32, c.y as f32), Vec2::new(w, h));
    ClassLayout {
        rect,
        stereo,
        attrs,
        ops,
        head_h,
    }
}

struct StateLayout {
    rect: Rect,
    actions: Vec<String>,
}

fn state_box(s: &UmlState) -> StateLayout {
    let mut actions = Vec::new();
    if let Some(e) = &s.entry {
        actions.push(format!("entry / {e}"));
    }
    if let Some(d) = &s.r#do {
        actions.push(format!("do / {d}"));
    }
    if let Some(x) = &s.exit {
        actions.push(format!("exit / {x}"));
    }
    let longest = std::iter::once(s.name.len())
        .chain(actions.iter().map(String::len))
        .max()
        .unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let w = (longest as f32 * CHAR_W + 28.0).max(150.0);
    #[allow(clippy::cast_precision_loss)]
    let h = 34.0 + actions.len() as f32 * 16.0;
    #[allow(clippy::cast_possible_truncation)]
    let rect = Rect::from_min_size(Pos2::new(s.x as f32, s.y as f32), Vec2::new(w, h));
    StateLayout { rect, actions }
}

fn edge_pt(a: Rect, b: Rect) -> Pos2 {
    let ac = a.center();
    let bc = b.center();
    let dx = bc.x - ac.x;
    let dy = bc.y - ac.y;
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

fn draw_maybe_dashed(painter: &egui::Painter, a: Pos2, b: Pos2, color: Color32, dashed: bool) {
    if !dashed {
        painter.line_segment([a, b], Stroke::new(1.3, color));
        return;
    }
    painter.add(egui::Shape::dashed_line(
        &[a, b],
        Stroke::new(1.3, color),
        5.0,
        4.0,
    ));
}

fn draw_open_arrow(painter: &egui::Painter, tip: Pos2, ang: f32, color: Color32) {
    let (s, c) = ang.sin_cos();
    let bx = tip.x - c * 11.0;
    let by = tip.y - s * 11.0;
    let l = Pos2::new(bx - s * 5.0, by + c * 5.0);
    let r = Pos2::new(bx + s * 5.0, by - c * 5.0);
    painter.line_segment([l, tip], Stroke::new(1.4, color));
    painter.line_segment([r, tip], Stroke::new(1.4, color));
}

fn draw_uml_triangle(
    painter: &egui::Painter,
    tip: Pos2,
    ang: f32,
    fill: Color32,
    stroke: Color32,
) {
    let (s, c) = ang.sin_cos();
    let bx = tip.x - c * 12.0;
    let by = tip.y - s * 12.0;
    let l = Pos2::new(bx - s * 6.0, by + c * 6.0);
    let r = Pos2::new(bx + s * 6.0, by - c * 6.0);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, l, r],
        fill,
        Stroke::new(1.3, stroke),
    ));
}

#[allow(clippy::many_single_char_names)]
fn draw_uml_diamond(
    painter: &egui::Painter,
    tip: Pos2,
    ang: f32,
    fill: Color32,
    stroke: Color32,
) {
    let (s, c) = ang.sin_cos();
    let a = Pos2::new(tip.x + c * 7.0 - s * 5.0, tip.y + s * 7.0 + c * 5.0);
    let b = Pos2::new(tip.x + c * 14.0, tip.y + s * 14.0);
    let d = Pos2::new(tip.x + c * 7.0 + s * 5.0, tip.y + s * 7.0 - c * 5.0);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, a, b, d],
        fill,
        Stroke::new(1.3, stroke),
    ));
    let _ = with_alpha(stroke, 0x20);
}
