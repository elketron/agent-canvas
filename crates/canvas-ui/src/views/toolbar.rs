//! Top toolbar, breadcrumbs, flow/UML/annotate/focus bars, and bottom-left `NavDock`.

use aether_components::{
    DockTree, Theme, Tone, Weight, button, kbd, pill_button, small_label, status_dot,
};
use canvas_core::{AnnotationStatus, CanvasMode, CanvasSummary, NodeKind};
use egui::{Align2, Color32, CornerRadius, Frame, Id, Margin, Order, Pos2, Rect, Stroke, Vec2};

use crate::app_view::CanvasAppView;
use crate::client::BackendCommand;
use crate::state::{
    AnnTool, BundlePathModal, NewCanvasModal, RelatedModal, SendAnnotsModal, dockable_items,
};
use crate::values::HexColor;
use crate::views::chrome::{
    Icon, flat_button, flat_button_enabled, group, icon_button,
};

impl CanvasAppView {
    pub(crate) fn render_toolbar(&mut self, ctx: &egui::Context, now_secs: f64) {
        let theme = self.theme.clone();
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.0).max(320.0);
        let wide = screen.width() > 1520.0;
        let compact = screen.width() < 1300.0;

        egui::Area::new(Id::unique("canvas_toolbar"))
            .order(Order::Middle)
            .fixed_pos(Pos2::new(12.0, 12.0))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.set_max_width(width);
                if compact {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        self.render_toolbar_canvas_group(ui, &theme, wide);
                        self.render_toolbar_mode_group(ui, &theme, wide, now_secs);
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        self.render_toolbar_add_group(ui, &theme);
                        self.render_toolbar_history_group(ui, &theme, now_secs);
                        self.render_toolbar_dock_group(ui, &theme);
                        self.render_toolbar_right(ui, &theme, wide, now_secs);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        self.render_toolbar_canvas_group(ui, &theme, wide);
                        self.render_toolbar_mode_group(ui, &theme, wide, now_secs);
                        self.render_toolbar_add_group(ui, &theme);
                        self.render_toolbar_history_group(ui, &theme, now_secs);
                        self.render_toolbar_dock_group(ui, &theme);
                        self.render_toolbar_right(ui, &theme, wide, now_secs);
                    });
                }
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_toolbar_canvas_group(&mut self, ui: &mut egui::Ui, theme: &Theme, wide: bool) {
        let p = theme.palette;
        let jump = if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl K" };
        group(ui, theme, |ui| {
            if wide {
                ui.label(
                    egui::RichText::new("◆ Agent Canvas")
                        .font(Weight::Bold.font(theme.type_scale.body))
                        .color(p.fg_bright),
                );
            }

            let active_label = self
                .canvases
                .iter()
                .find(|c| c.id == self.canvas_id)
                .map_or_else(
                    || self.canvas_id.clone(),
                    |c| format!("{} {} ({})", mode_icon(c.mode), c.name, c.nodes),
                );

            let mut switch_to: Option<String> = None;
            ui.scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
                visuals.widgets.inactive.bg_stroke = Stroke::NONE;
                visuals.widgets.hovered.weak_bg_fill = p.surface_alt;
                visuals.widgets.hovered.bg_fill = p.surface_alt;
                visuals.widgets.hovered.bg_stroke = Stroke::NONE;
                visuals.widgets.active.weak_bg_fill = p.surface_alt;
                visuals.widgets.active.bg_fill = p.surface_alt;
                visuals.widgets.active.bg_stroke = Stroke::NONE;
                visuals.selection.bg_fill = p.accent;
                visuals.selection.stroke = Stroke::new(1.0, p.accent_fg);

                egui::ComboBox::from_id_salt("canvas_selector")
                    .width(200.0)
                    .selected_text(
                        egui::RichText::new(active_label)
                            .font(Weight::SemiBold.font(theme.type_scale.body))
                            .color(p.fg_bright),
                    )
                    .show_ui(ui, |ui| {
                        for c in &self.canvases {
                            let lbl = format!(
                                "{} {} ({})",
                                mode_icon(c.mode),
                                c.name,
                                c.nodes
                            );
                            if ui.selectable_label(c.id == self.canvas_id, lbl).clicked() {
                                switch_to = Some(c.id.clone());
                            }
                        }
                    });
            });
            if let Some(cid) = switch_to {
                self.load_canvas(&cid, None, false, false, None);
            }

            if !self.session.is_empty() {
                Frame::new()
                    .fill(p.accent_deep)
                    .stroke(Stroke::new(1.0, p.accent_border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!("session {}", self.session))
                                .font(Weight::Regular.font(theme.type_scale.status))
                                .color(p.accent_soft),
                        );
                    });
            }

            if flat_button(ui, theme, jump, false, Tone::Neutral, None)
                .on_hover_text("Jump to a board or canvas")
                .clicked()
            {
                self.open_switcher();
            }
            if icon_button(ui, theme, Icon::Plus, "New canvas").clicked() {
                self.new_canvas_modal = Some(NewCanvasModal {
                    name: String::new(),
                    mode_idx: 0,
                });
            }
            if icon_button(ui, theme, Icon::Link, "Related canvases").clicked() {
                self.related_modal = Some(RelatedModal::default());
            }
            if icon_button(ui, theme, Icon::Download, "Export canvas (.acanvas or offline HTML)").clicked() {
                self.bundle_modal = Some(BundlePathModal {
                    is_export: true,
                    html: false,
                    path: format!("{}.acanvas", self.canvas_id),
                });
            }
            if icon_button(ui, theme, Icon::Upload, "Import .acanvas bundle").clicked() {
                self.bundle_modal = Some(BundlePathModal {
                    is_export: false,
                    html: false,
                    path: String::new(),
                });
            }
            if icon_button(ui, theme, Icon::Trash, "Delete canvas").clicked() {
                self.confirm_delete_canvas = true;
            }
        });
    }

    fn render_toolbar_mode_group(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        wide: bool,
        now_secs: f64,
    ) {
        group(ui, theme, |ui| {
            for (m, lbl) in [
                (CanvasMode::Board, "Board"),
                (CanvasMode::Diagram, "Diagram"),
                (CanvasMode::Ui, "UI"),
                (CanvasMode::Uml, "UML"),
            ] {
                let label = if wide {
                    format!("{} {lbl}", mode_icon(m))
                } else {
                    lbl.to_owned()
                };
                if flat_button(ui, theme, &label, self.mode == m, Tone::Accent, None).clicked() {
                    self.set_mode(m, now_secs);
                }
            }
        });
    }

    fn render_toolbar_add_group(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        group(ui, theme, |ui| {
            if self.mode == CanvasMode::Ui {
                if flat_button(ui, theme, "App", false, Tone::Neutral, None).clicked() {
                    self.add_starter_node(NodeKind::Ui, None);
                }
                if flat_button(ui, theme, "Note", false, Tone::Neutral, None).clicked() {
                    self.add_starter_node(NodeKind::Note, None);
                }
                if flat_button(ui, theme, "Mermaid", false, Tone::Neutral, None).clicked() {
                    self.add_starter_node(NodeKind::Diagram, None);
                }
            } else {
                if matches!(self.mode, CanvasMode::Board | CanvasMode::Diagram)
                    && flat_button(ui, theme, "Box", self.drawing_boxes, Tone::Accent, None)
                        .on_hover_text("Drag to draw a box · Ctrl-click two boxes to connect")
                        .clicked()
                {
                    let draw = !self.drawing_boxes;
                    self.set_annotating(false);
                    self.set_linking(false);
                    self.drawing_boxes = draw;
                }
                for (label, kind) in [
                    ("Card", NodeKind::Card),
                    ("Group", NodeKind::Group),
                    ("Note", NodeKind::Note),
                    ("HTML", NodeKind::Html),
                    ("Mermaid", NodeKind::Diagram),
                ] {
                    if flat_button(ui, theme, label, false, Tone::Neutral, None).clicked() {
                        self.add_starter_node(kind, None);
                    }
                }
                if flat_button(ui, theme, "Link", self.linking, Tone::Info, None).clicked() {
                    self.set_linking(!self.linking);
                }
                if flat_button(ui, theme, "Annotate", self.annotating, Tone::Warn, None)
                    .clicked()
                {
                    self.set_annotating(!self.annotating);
                }
            }
        });
    }

    fn render_toolbar_history_group(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        now_secs: f64,
    ) {
        group(ui, theme, |ui| {
            let undo = self.history.can_undo();
            let redo = self.history.can_redo();
            let undo_resp =
                flat_button_enabled(ui, theme, "↶", undo, false, Tone::Neutral, None)
                    .on_hover_text("Undo (Ctrl+Z)");
            if undo && undo_resp.clicked() {
                self.run_undo(false, now_secs);
            }
            let redo_resp =
                flat_button_enabled(ui, theme, "↷", redo, false, Tone::Neutral, None)
                    .on_hover_text("Redo (Ctrl+Y)");
            if redo && redo_resp.clicked() {
                self.run_undo(true, now_secs);
            }
        });
    }

    fn render_toolbar_dock_group(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        if self.mode != CanvasMode::Ui {
            return;
        }
        group(ui, theme, |ui| {
            if flat_button(ui, theme, "⊞ Auto-tile", false, Tone::Neutral, None).clicked()
                && let Some(c) = &self.canvas
            {
                let items = dockable_items(&c.nodes);
                self.dock_tree = DockTree::auto_layout(&items);
                self.dock_ws.maximized_pane = None;
                self.persist_dock_layout();
            }
            if !self.dock_tree.minimized.is_empty()
                && flat_button(ui, theme, "Restore all", false, Tone::Info, None).clicked()
            {
                self.dock_tree.restore_all();
                self.persist_dock_layout();
            }
        });
    }

    fn render_toolbar_right(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        wide: bool,
        now_secs: f64,
    ) {
        let p = theme.palette;
        if self.mode != CanvasMode::Ui {
            group(ui, theme, |ui| {
                if flat_button(ui, theme, "−", false, Tone::Neutral, None)
                    .on_hover_text("Zoom out")
                    .clicked()
                {
                    self.camera.zoom_at(self.ui_rect.center(), 1.0 / 1.2);
                }
                let pct = format!("{}%", (self.camera.k * 100.0).round());
                if flat_button(ui, theme, &pct, false, Tone::Neutral, None)
                    .on_hover_text("Reset to 100%")
                    .clicked()
                {
                    let c = self.ui_rect.center();
                    self.camera.zoom_at(c, 1.0 / self.camera.k);
                }
                if flat_button(ui, theme, "+", false, Tone::Neutral, None)
                    .on_hover_text("Zoom in")
                    .clicked()
                {
                    self.camera.zoom_at(self.ui_rect.center(), 1.2);
                }
                if flat_button(ui, theme, "Fit", false, Tone::Neutral, None)
                    .on_hover_text("Fit all (F)")
                    .clicked()
                {
                    self.fit_all(true, now_secs);
                }
            });
        }
        group(ui, theme, |ui| {
            ui.add_space(4.0);
            let dot_c = if self.live { p.ok } else { p.err };
            status_dot(ui, dot_c, 7.0);
            if wide {
                ui.add_space(3.0);
                small_label(ui, theme, if self.live { "live" } else { "offline" });
            }
            ui.add_space(4.0);
        });
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_subbars(&mut self, ctx: &egui::Context, now_secs: f64) {
        let p = self.theme.palette;
        let theme = self.theme.clone();
        let top = if ctx.content_rect().width() < 1300.0 {
            98.0
        } else {
            56.0
        };

        // Breadcrumbs (drill-down subgraphs), floating under the toolbar.
        let trail = self.build_trail();
        if !trail.is_empty()
            && let Some(c) = &self.canvas
        {
            let cur_name = c.name.clone();
            egui::Area::new(Id::unique("canvas_breadcrumbs"))
                .order(Order::Middle)
                .fixed_pos(Pos2::new(12.0, top))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (idx, item) in trail.iter().enumerate() {
                                    if flat_button(
                                        ui,
                                        &theme,
                                        &item.name,
                                        false,
                                        Tone::Neutral,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        let next_trail = trail[..idx].to_vec();
                                        self.load_canvas(
                                            &item.id,
                                            item.from_node_id.clone(),
                                            true,
                                            false,
                                            Some(next_trail),
                                        );
                                    }
                                    small_label(ui, &theme, "›");
                                }
                                ui.label(
                                    egui::RichText::new(cur_name)
                                        .font(Weight::SemiBold.font(theme.type_scale.status))
                                        .color(p.fg_bright),
                                );
                            });
                        });
                });
        }

        // Flow walkthrough bar (Diagram mode).
        if self.mode == CanvasMode::Diagram
            && !self.annotating
            && let Some(c) = &self.canvas
            && let Some(flows) = c.flows.as_deref()
            && !flows.is_empty()
        {
            let flows = flows.to_vec();
            egui::Area::new(Id::unique("canvas_flowbar"))
                .order(Order::Middle)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, top))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if pill_button(
                                    ui,
                                    &theme,
                                    "Explore",
                                    self.flow_id.is_none(),
                                    Tone::Accent,
                                )
                                .clicked()
                                {
                                    self.flow_id = None;
                                    self.flow_step = 0;
                                }
                                for f in &flows {
                                    let active = self.flow_id.as_deref() == Some(f.id.as_str());
                                    if pill_button(ui, &theme, &f.name, active, Tone::Accent)
                                        .clicked()
                                    {
                                        self.flow_id = Some(f.id.clone());
                                        self.flow_step = 0;
                                        if let Some(first) = f.steps.first() {
                                            let nid = first.node_id.clone();
                                            self.focus_node(&nid, now_secs);
                                        }
                                    }
                                }
                                if let Some(fid) = &self.flow_id
                                    && let Some(flow) = flows.iter().find(|f| f.id == *fid)
                                {
                                    ui.separator();
                                    let cap = flow
                                        .steps
                                        .get(self.flow_step)
                                        .map_or("", |s| s.caption.as_str());
                                    ui.label(
                                        egui::RichText::new(cap)
                                            .font(Weight::Regular.font(theme.type_scale.status))
                                            .color(p.fg),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let has_next = self.flow_step + 1 < flow.steps.len();
                                            if flat_button_enabled(
                                                ui,
                                                &theme,
                                                "→",
                                                has_next,
                                                false,
                                                Tone::Neutral,
                                                None,
                                            )
                                            .clicked()
                                                && has_next
                                            {
                                                self.step_flow(1, now_secs);
                                            }
                                            small_label(
                                                ui,
                                                &theme,
                                                format!(
                                                    "{}/{}",
                                                    self.flow_step + 1,
                                                    flow.steps.len().max(1)
                                                ),
                                            );
                                            let has_prev = self.flow_step > 0;
                                            if flat_button_enabled(
                                                ui,
                                                &theme,
                                                "←",
                                                has_prev,
                                                false,
                                                Tone::Neutral,
                                                None,
                                            )
                                            .clicked()
                                                && has_prev
                                            {
                                                self.step_flow(-1, now_secs);
                                            }
                                        },
                                    );
                                }
                            });
                        });
                });
        }

        // UML view bar.
        if self.mode == CanvasMode::Uml && !self.annotating {
            let views = self.uml_view_tabs();
            egui::Area::new(Id::unique("canvas_umlbar"))
                .order(Order::Middle)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, top))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (view, label) in views {
                                    let active = self.uml_view == view;
                                    if pill_button(ui, &theme, &label, active, Tone::Accent)
                                        .clicked()
                                    {
                                        self.uml_view = view;
                                        self.uml_sel = None;
                                        self.fit_all(true, now_secs);
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if flat_button(
                                            ui,
                                            &theme,
                                            "Code",
                                            true,
                                            Tone::Accent,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            self.client.send(BackendCommand::GenerateUmlCode {
                                                canvas_id: self.canvas_id.clone(),
                                                lang: "typescript".to_owned(),
                                            });
                                        }
                                    },
                                );
                            });
                        });
                });
        }

        // Annotate toolbar.
        if self.annotating {
            let open_ids: Vec<String> = self
                .active_annotations()
                .into_iter()
                .filter(|a| a.status == AnnotationStatus::Open)
                .map(|a| a.id.clone())
                .collect();
            let open_cnt = open_ids.len();
            egui::Area::new(Id::unique("canvas_annotbar"))
                .order(Order::Middle)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, top))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.accent_border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (tool, lbl) in [
                                    (AnnTool::Pin, "Pin (P)"),
                                    (AnnTool::Stroke, "Pen (B)"),
                                    (AnnTool::Arrow, "Arrow (R)"),
                                    (AnnTool::Rect, "Box (X)"),
                                    (AnnTool::Text, "Text (T)"),
                                ] {
                                    if pill_button(
                                        ui,
                                        &theme,
                                        lbl,
                                        self.ann_tool == tool,
                                        Tone::Accent,
                                    )
                                    .clicked()
                                    {
                                        self.ann_tool = tool;
                                    }
                                }
                                ui.separator();
                                for hex in ["#e05a5a", "#d4a843", "#7ab4e8", "#4caf82"] {
                                    let col = HexColor::parse_or(Some(hex), p.err).color();
                                    let active = self.ann_color == hex;
                                    let (r, resp) = ui.allocate_exact_size(
                                        Vec2::splat(18.0),
                                        egui::Sense::click(),
                                    );
                                    ui.painter().circle_filled(r.center(), 6.0, col);
                                    if active {
                                        ui.painter().circle_stroke(
                                            r.center(),
                                            8.0,
                                            Stroke::new(1.5, p.fg_bright),
                                        );
                                    }
                                    if resp.clicked() {
                                        hex.clone_into(&mut self.ann_color);
                                    }
                                }
                                ui.separator();
                                if flat_button_enabled(
                                    ui,
                                    &theme,
                                    "Clear",
                                    open_cnt > 0,
                                    false,
                                    Tone::Neutral,
                                    None,
                                )
                                .clicked()
                                    && open_cnt > 0
                                {
                                    for id in open_ids {
                                        if let Some(c) = &mut self.canvas
                                            && let Some(anns) = &mut c.annotations
                                        {
                                            anns.retain(|a| a.id != id);
                                        }
                                        self.client.send(BackendCommand::DeleteAnnotation { id });
                                    }
                                }
                                if flat_button_enabled(
                                    ui,
                                    &theme,
                                    &format!("Send to agent ({open_cnt})"),
                                    open_cnt > 0,
                                    open_cnt > 0,
                                    Tone::Accent,
                                    None,
                                )
                                .clicked()
                                    && open_cnt > 0
                                {
                                    self.send_annots_modal = Some(SendAnnotsModal {
                                        summary: format!(
                                            "{open_cnt} open mark{}",
                                            if open_cnt == 1 { "" } else { "s" }
                                        ),
                                        message: String::new(),
                                    });
                                }
                                if flat_button(ui, &theme, "Done", false, Tone::Neutral, Some("Esc"))
                                    .clicked()
                                {
                                    self.set_annotating(false);
                                }
                            });
                        });
                });
        }
    }

    pub(crate) fn render_hint(&mut self, ctx: &egui::Context) {
        if self.mode == CanvasMode::Ui {
            return;
        }
        let compact = ctx.content_rect().width() < 1100.0;
        let hint = match self.mode {
            _ if self.link_from.is_some() && !self.linking => "Ctrl-click another node to connect · Esc to cancel",
            _ if self.drawing_boxes => "Drag to draw · Double-click to edit · Ctrl-click to connect · Shift-drag to zoom · Esc to finish",
            CanvasMode::Board if self.focused_board.is_some() => {
                "Click another board to hop · Esc or F for the overview"
            }
            CanvasMode::Board if compact => {
                "Click to focus · Drag to pan · Shift-drag to zoom · F to fit"
            }
            CanvasMode::Board => {
                "Click to focus · Drag to pan · Ctrl-click to connect · Shift-drag or Ctrl/⌘ + scroll to zoom · F to fit"
            }
            CanvasMode::Diagram if compact => {
                "Alt+Click to inspect · Ctrl-click to connect · Shift-drag to zoom · F to fit"
            }
            CanvasMode::Diagram => {
                "Click to enter a subgraph · Alt+Click to inspect · Backspace to go up · Ctrl-click to connect · Shift-drag to zoom · F to fit"
            }
            CanvasMode::Uml if compact => "Click a box · drag to move · F to fit",
            CanvasMode::Uml => {
                "Click a box to inspect it · drag to rearrange · Ctrl+Z undoes · F to fit"
            }
            CanvasMode::Ui => "",
        };
        if hint.is_empty() {
            return;
        }
        let color = self.theme.palette.fg_dim;
        egui::Area::new(Id::unique("canvas_hint"))
            .order(Order::Middle)
            .interactable(false)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -10.0))
            .show(ctx, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(hint)
                            .font(Weight::Regular.font(self.theme.type_scale.body))
                            .color(color),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
    }

    pub(crate) fn render_overlays(&mut self, ctx: &egui::Context, now_secs: f64) {
        self.render_focus_bar(ctx, now_secs);
        self.render_navdock(ctx);
        self.render_minimap(ctx, now_secs);
        self.render_modals(ctx, now_secs);
    }

    fn render_focus_bar(&mut self, ctx: &egui::Context, now_secs: f64) {
        if self.mode != CanvasMode::Board {
            return;
        }
        let Some(fid) = self.focused_board.clone() else {
            return;
        };
        let order: Vec<(String, String)> = self
            .reading_order()
            .into_iter()
            .map(|n| (n.id.clone(), n.title.clone()))
            .collect();
        let Some(idx) = order.iter().position(|(id, _)| *id == fid) else {
            return;
        };
        let p = self.theme.palette;
        let theme = self.theme.clone();
        egui::Area::new(Id::unique("canvas_focus_bar"))
            .order(Order::Middle)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -34.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(order.len() > 1, egui::Button::new("‹"))
                                .clicked()
                            {
                                self.hop_reading(-1, now_secs);
                            }
                            ui.label(
                                egui::RichText::new(&order[idx].1)
                                    .font(Weight::SemiBold.font(theme.type_scale.body))
                                    .color(p.fg_bright),
                            );
                            small_label(ui, &theme, format!("{}/{}", idx + 1, order.len()));
                            if ui
                                .add_enabled(order.len() > 1, egui::Button::new("›"))
                                .clicked()
                            {
                                self.hop_reading(1, now_secs);
                            }
                            ui.separator();
                            if button(ui, &theme, "Overview", Tone::Neutral, Some("Esc")).clicked()
                            {
                                self.unfocus_board(true, now_secs);
                            }
                        });
                    });
            });
    }

    fn render_navdock(&mut self, ctx: &egui::Context) {
        let has_hist = self.nav.len() > 1;
        let linked: Vec<CanvasSummary> = self
            .canvas
            .as_ref()
            .and_then(|c| c.links.as_deref().map(|links| (c.id.as_str(), links)))
            .map_or_default(|(cid, links)| {
                links
                    .iter()
                    .filter(|id| id.as_str() != cid)
                    .filter_map(|id| self.canvases.iter().find(|s| &s.id == id).cloned())
                    .collect()
            });
        if !has_hist && linked.is_empty() {
            return;
        }
        let p = self.theme.palette;
        let theme = self.theme.clone();
        egui::Area::new(Id::unique("canvas_navdock"))
            .order(Order::Middle)
            .anchor(Align2::LEFT_BOTTOM, Vec2::new(12.0, -38.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if has_hist {
                                if ui
                                    .add_enabled(self.nav_index > 0, egui::Button::new("←"))
                                    .on_hover_text("Back (Alt+←)")
                                    .clicked()
                                {
                                    self.go_nav(-1);
                                }
                                if ui
                                    .add_enabled(
                                        self.nav_index + 1 < self.nav.len(),
                                        egui::Button::new("→"),
                                    )
                                    .on_hover_text("Forward (Alt+→)")
                                    .clicked()
                                {
                                    self.go_nav(1);
                                }
                            }
                            if !linked.is_empty() {
                                if has_hist {
                                    ui.separator();
                                }
                                small_label(ui, &theme, "RELATED");
                                for s in linked {
                                    let lbl = format!("{} {} ({})", mode_icon(s.mode), s.name, s.nodes);
                                    if pill_button(ui, &theme, &lbl, false, Tone::Neutral).clicked()
                                    {
                                        self.load_canvas(&s.id, None, false, false, None);
                                    }
                                }
                                if icon_button(ui, &theme, Icon::Plus, "Relate another canvas")
                                    .clicked()
                                {
                                    self.related_modal = Some(RelatedModal::default());
                                }
                            }
                        });
                    });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_minimap(&mut self, ctx: &egui::Context, now_secs: f64) {
        if self.mode == CanvasMode::Ui || self.canvas.is_none() {
            return;
        }
        let p = self.theme.palette;
        let theme = self.theme.clone();
        let right_offset = if self.inspector_open() { -394.0 } else { -12.0 };
        egui::Area::new(Id::unique("canvas_minimap"))
            .order(Order::Middle)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(right_offset, -12.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(204.0);
                        ui.horizontal(|ui| {
                            small_label(ui, &theme, "MAP");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let glyph = if self.minimap_open { "▾" } else { "▸" };
                                    if ui.small_button(glyph).clicked() {
                                        self.minimap_open = !self.minimap_open;
                                    }
                                },
                            );
                        });
                        if !self.minimap_open {
                            return;
                        }
                        let (mm_rect, resp) = ui.allocate_exact_size(
                            Vec2::new(192.0, 118.0),
                            egui::Sense::click_and_drag(),
                        );
                        let painter = ui.painter().with_clip_rect(mm_rect);
                        painter.rect_filled(mm_rect, CornerRadius::same(2), p.bg_deep);

                        let visible = self.visible_canvas_rect();
                        let view_tl = self.camera.to_world(visible.min);
                        let view_br = self.camera.to_world(visible.max);
                        let view_world = Rect::from_min_max(view_tl, view_br);

                        let items: Vec<(Option<String>, Rect, bool, Option<NodeKind>)> =
                            if self.mode == CanvasMode::Uml {
                                self.uml_visible_boxes()
                                    .into_iter()
                                    .map(|r| (None, r, false, None))
                                    .collect()
                            } else {
                                self.visible_nodes()
                                    .into_iter()
                                    .map(|n| {
                                        let hot = self.focused_board.as_deref() == Some(&n.id)
                                            || self.selected_node.as_deref() == Some(&n.id);
                                        (
                                            Some(n.id.clone()),
                                            Self::effective_rect(n),
                                            hot,
                                            Some(n.kind),
                                        )
                                    })
                                    .collect()
                            };

                        let mut bounds = view_world;
                        for (_, r, _, _) in &items {
                            bounds = bounds.union(*r);
                        }
                        let inner = mm_rect.shrink(6.0);
                        let s = (inner.width() / bounds.width().max(1.0))
                            .min(inner.height() / bounds.height().max(1.0));
                        let ox = inner.center().x - bounds.center().x * s;
                        let oy = inner.center().y - bounds.center().y * s;
                        let to_mm = |r: Rect| {
                            Rect::from_min_max(
                                Pos2::new(r.min.x * s + ox, r.min.y * s + oy),
                                Pos2::new(r.max.x * s + ox, r.max.y * s + oy),
                            )
                        };

                        for (_, r, hot, kind) in &items {
                            let mr = to_mm(*r);
                            let color = if *hot {
                                p.accent_hi
                            } else {
                                match kind {
                                    Some(NodeKind::Html) => p.info,
                                    Some(NodeKind::Diagram) => p.accent_soft,
                                    Some(NodeKind::Note) => p.warn,
                                    Some(NodeKind::Box | NodeKind::Card) => p.ok,
                                    Some(NodeKind::Group) => aether_components::with_alpha(
                                        p.accent_soft,
                                        0x33,
                                    ),
                                    Some(NodeKind::Ui) | None => p.surface_alt,
                                }
                            };
                            painter.rect_filled(mr, 1.5, color);
                        }
                        painter.rect_stroke(
                            to_mm(view_world),
                            2.0,
                            Stroke::new(1.0, p.accent_soft),
                            egui::StrokeKind::Inside,
                        );

                        if resp.dragged()
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            let wx = (pos.x - ox) / s;
                            let wy = (pos.y - oy) / s;
                            let center = self.visible_canvas_rect().center();
                            let next_x = center.x - wx * self.camera.k;
                            let next_y = center.y - wy * self.camera.k;
                            self.camera.restore((next_x, next_y, self.camera.k));
                        } else if resp.clicked()
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            for (nid, r, _, _) in items.into_iter().rev() {
                                if let Some(id) = nid
                                    && to_mm(r).contains(pos)
                                {
                                    self.focus_node(&id, now_secs);
                                    break;
                                }
                            }
                        }
                    });
            });
        let _ = (kbd, Color32::PLACEHOLDER);
    }

}

pub(crate) const fn mode_icon(mode: CanvasMode) -> &'static str {
    match mode {
        CanvasMode::Board => "▦",
        CanvasMode::Diagram => "◈",
        CanvasMode::Ui => "⊞",
        CanvasMode::Uml => "◫",
    }
}
