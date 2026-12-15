//! Modal dialogs: Node Editor, Quick Switcher, Related Canvases, New Canvas, Annotations, Code, Bundles.

use std::collections::HashSet;
use std::path::PathBuf;

use aether_components::{
    PaletteEntry, PaletteOutcome, Tone, badge, button, command_palette, segmented, small_label,
    text_area, text_input,
};
use canvas_core::{AnnotationStatus, NodeKind};
use egui::{Align2, CornerRadius, Frame, Id, Key, Margin, Order, Stroke, Vec2};
use serde_json::json;

use crate::app_view::CanvasAppView;
use crate::client::BackendCommand;
use crate::state::{EditorModal, SwitcherModal, UndoOp, VersionEntry, version_entry};
use crate::views::toolbar::mode_icon;

impl CanvasAppView {
    pub(crate) fn open_editor(&mut self, node_id: &str) {
        let Some(n) = self
            .canvas
            .as_ref()
            .and_then(|c| c.nodes.iter().find(|x| x.id == node_id))
            .cloned()
        else {
            return;
        };
        let mut versions = vec![VersionEntry {
            label: format!("v{} · current", n.history.len() + 1),
            title: n.title.clone(),
            content: n.content.clone(),
        }];
        for (i, h) in n.history.iter().enumerate().rev() {
            versions.push(version_entry(i, h));
        }
        self.editor_modal = Some(EditorModal {
            node_id: n.id,
            kind: n.kind,
            author: format!("{:?}", n.author).to_ascii_lowercase(),
            title: n.title,
            content: n.content,
            subtitle: n.subtitle.unwrap_or_default(),
            group: n.group.unwrap_or_default(),
            meta: n.meta.unwrap_or_default(),
            sub_canvas_id: n.sub_canvas_id.unwrap_or_default(),
            color: n.color.unwrap_or_else(|| "#8a82cc".to_owned()),
            versions,
            selected_version: 0,
        });
    }

    pub(crate) fn open_annot_modal(&mut self, ann_id: &str) {
        let Some(c) = &self.canvas else {
            return;
        };
        let Some(a) = c.annotations.as_deref().and_then(|anns| anns.iter().find(|x| x.id == ann_id)) else {
            return;
        };
        let where_label = a
            .node_id
            .as_deref()
            .and_then(|nid| c.nodes.iter().find(|n| n.id == nid))
            .map_or_else(|| "on the canvas".to_owned(), |n| format!("on “{}”", n.title));
        self.annot_modal = Some(crate::state::AnnotModal {
            id: a.id.clone(),
            is_text_label: matches!(a.kind, canvas_core::AnnotationKind::Text | canvas_core::AnnotationKind::Rect),
            is_rect: a.kind == canvas_core::AnnotationKind::Rect,
            where_label,
            text: a.text.clone(),
            original_text: a.text.clone(),
            reply: a.reply.clone(),
            is_sent: a.status == AnnotationStatus::Sent,
        });
    }

    pub(crate) fn open_switcher(&mut self) {
        self.switcher_modal = Some(SwitcherModal {
            query: String::new(),
            selected_idx: 0,
            loading: true,
        });
        self.client.send(BackendCommand::LoadBoards {
            session: self.browse_scope.clone(),
        });
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_modals(&mut self, ctx: &egui::Context, now_secs: f64) {
        if self.switcher_modal.is_some()
            || self.editor_modal.is_some()
            || self.annot_modal.is_some()
            || self.send_annots_modal.is_some()
            || self.new_canvas_modal.is_some()
            || self.related_modal.is_some()
            || self.code_modal.is_some()
            || self.bundle_modal.is_some()
            || self.confirm_delete_node.is_some()
            || self.confirm_delete_canvas
        {
            crate::views::chrome::modal_scrim(ctx);
        }
        self.render_switcher_modal(ctx, now_secs);
        self.render_editor_modal(ctx);
        self.render_annot_modal(ctx);
        self.render_send_annots_modal(ctx);
        self.render_new_canvas_modal(ctx);
        self.render_related_modal(ctx);
        self.render_code_modal(ctx, now_secs);
        self.render_bundle_modal(ctx);
        self.render_confirm_modals(ctx);
    }

    fn render_switcher_modal(&mut self, ctx: &egui::Context, now_secs: f64) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.switcher_modal = None;
            return;
        }
        let Some(mut sw) = self.switcher_modal.take() else {
            return;
        };
        let q = sw.query.trim().to_ascii_lowercase();
        let mut entries = Vec::new();

        for b in &self.boards {
            if !q.is_empty()
                && !b.title.to_ascii_lowercase().contains(&q)
                && !b.canvas_name.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            let mine = b.canvas_id == self.canvas_id;
            entries.push(PaletteEntry {
                id: format!("board:{}:{}", b.canvas_id, b.id),
                label: b.title.clone(),
                meta: if mine {
                    b.kind.label().to_owned()
                } else {
                    b.canvas_name.clone()
                },
                group: if mine {
                    "Here".to_owned()
                } else {
                    "Board".to_owned()
                },
                tone: if mine { Tone::Accent } else { Tone::Info },
            });
        }
        for c in &self.canvases {
            if !q.is_empty()
                && !c.name.to_ascii_lowercase().contains(&q)
                && !c.id.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            entries.push(PaletteEntry {
                id: format!("canvas:{}", c.id),
                label: c.name.clone(),
                meta: format!("{} items · {}", c.nodes, c.mode.label()),
                group: "Canvas".to_owned(),
                tone: Tone::Neutral,
            });
        }

        // A canvas name also matches every board it contains. Show the canvas first.
        if !q.is_empty() {
            entries.sort_by_key(|entry| !entry.id.starts_with("canvas:"));
        }
        match command_palette(
            ctx,
            &self.theme,
            Id::unique("canvas_quick_switcher"),
            "JUMP",
            &mut sw.query,
            &mut sw.selected_idx,
            &entries,
        ) {
            PaletteOutcome::Open => {
                self.switcher_modal = Some(sw);
            }
            PaletteOutcome::Closed => {}
            PaletteOutcome::Selected(chosen) => {
                if let Some(cid) = chosen.strip_prefix("canvas:") {
                    self.load_canvas(cid, None, false, false, None);
                } else if let Some(rest) = chosen.strip_prefix("board:")
                    && let Some((cid, nid)) = rest.split_once(':')
                {
                    if cid == self.canvas_id {
                        self.focus_node(nid, now_secs);
                    } else {
                        self.load_canvas(cid, Some(nid.to_owned()), false, false, None);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_editor_modal(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.editor_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;
        let mut save = false;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        if ctx.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(Key::S)) {
            save = true;
        }

        egui::Area::new(Id::unique("node_editor_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        if ed.kind == NodeKind::Box {
                            ui.set_width(360.0);
                            badge(ui, &theme, "BOX LABEL", Tone::Accent);
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                                save = true;
                            }
                            text_area(ui, &theme, &mut ed.title, "Label text", 3).request_focus();
                            ui.horizontal(|ui| {
                                if button(ui, &theme, "Save", Tone::Accent, Some("Enter")).clicked() {
                                    save = true;
                                }
                                if button(ui, &theme, "Cancel", Tone::Neutral, Some("Esc")).clicked() {
                                    keep_open = false;
                                }
                                small_label(ui, &theme, "Shift+Enter for a new line");
                            });
                            return;
                        }
                        ui.set_width(720.0);
                        ui.horizontal(|ui| {
                            badge(ui, &theme, ed.kind.label(), Tone::Accent);
                            ui.add_space(4.0);
                            text_input(ui, &theme, &mut ed.title, "Title");
                        });
                        if ed.versions.len() > 1 {
                            ui.add_space(4.0);
                            let mut sel = ed.selected_version;
                            let labels: Vec<&str> =
                                ed.versions.iter().map(|v| v.label.as_str()).collect();
                            if aether_components::select(
                                ui,
                                &theme,
                                Id::unique("ed_versions"),
                                &mut sel,
                                &labels,
                            ) {
                                ed.selected_version = sel;
                                if let Some(v) = ed.versions.get(sel) {
                                    ed.title.clone_from(&v.title);
                                    ed.content.clone_from(&v.content);
                                }
                            }
                        }

                        if matches!(ed.kind, NodeKind::Card | NodeKind::Group) {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.set_width(700.0);
                                text_input(ui, &theme, &mut ed.subtitle, "Subtitle");
                            });
                            ui.horizontal(|ui| {
                                text_input(ui, &theme, &mut ed.group, "Group / Layer");
                                text_input(ui, &theme, &mut ed.meta, "Meta");
                                text_input(ui, &theme, &mut ed.sub_canvas_id, "Subgraph canvas id");
                                text_input(ui, &theme, &mut ed.color, "#8a82cc");
                            });
                        }

                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .id_salt("ed_content_scroll")
                            .max_height(380.0)
                            .show(ui, |ui| {
                                text_area(ui, &theme, &mut ed.content, "Content…", 18);
                            });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            small_label(ui, &theme, format!("by {} · id {}", ed.author, ed.node_id));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "Save", Tone::Accent, Some("⌃S")).clicked() {
                                    save = true;
                                }
                                if button(ui, &theme, "Cancel", Tone::Neutral, Some("Esc")).clicked()
                                {
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });

        if save {
            let mut patch = json!({
                "title": ed.title,
                "content": ed.content,
            });
            if matches!(ed.kind, NodeKind::Card | NodeKind::Group) {
                patch["subtitle"] = json!(ed.subtitle);
                patch["group"] = json!(ed.group);
                patch["meta"] = json!(ed.meta);
                patch["subCanvasId"] = json!(ed.sub_canvas_id);
                patch["color"] = json!(ed.color);
            }
            if !matches!(ed.kind, NodeKind::Html | NodeKind::Diagram)
                && let Some(c) = &mut self.canvas
                && let Some(n) = c.nodes.iter_mut().find(|x| x.id == ed.node_id)
            {
                n.title.clone_from(&ed.title);
                n.content.clone_from(&ed.content);
                n.rev += 1;
            }
            if let Some(c) = &self.canvas {
                self.lua_registry.sync_canvas(c, &self.theme);
            }
            self.client.send(BackendCommand::PatchNode {
                node_id: ed.node_id.clone(),
                patch,
                refresh_canvas: true,
            });
            keep_open = false;
        }

        if keep_open {
            self.editor_modal = Some(ed);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_annot_modal(&mut self, ctx: &egui::Context) {
        let Some(mut am) = self.annot_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }

        egui::Area::new(Id::unique("annot_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            badge(
                                ui,
                                &theme,
                                if am.is_text_label { "LABEL" } else { "COMMENT" },
                                Tone::Warn,
                            );
                            small_label(ui, &theme, &am.where_label);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "🗑", Tone::Err, None).clicked() {
                                    if let Some(c) = &mut self.canvas
                                        && let Some(anns) = &mut c.annotations
                                    {
                                        anns.retain(|a| a.id != am.id);
                                    }
                                    self.client.send(BackendCommand::DeleteAnnotation {
                                        id: am.id.clone(),
                                    });
                                    keep_open = false;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let submit = am.is_rect && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                        let label = text_area(
                            ui,
                            &theme,
                            &mut am.text,
                            if am.is_text_label {
                                "Label text"
                            } else {
                                "What should your agent do here?"
                            },
                            4,
                        );
                        if am.is_rect {
                            label.request_focus();
                        }
                        if !am.reply.is_empty() {
                            ui.add_space(4.0);
                            small_label(ui, &theme, format!("Agent: {}", am.reply));
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            small_label(
                                ui,
                                &theme,
                                if am.is_sent {
                                    "sent to the agent"
                                } else {
                                    "not sent yet"
                                },
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "Save", Tone::Accent, None).clicked() || submit {
                                    let trimmed = am.text.trim().to_owned();
                                    if trimmed.is_empty() && !am.is_rect {
                                        if let Some(c) = &mut self.canvas
                                            && let Some(anns) = &mut c.annotations
                                        {
                                            anns.retain(|a| a.id != am.id);
                                        }
                                        self.client.send(BackendCommand::DeleteAnnotation {
                                            id: am.id.clone(),
                                        });
                                    } else if trimmed != am.original_text {
                                        self.client.send(BackendCommand::PatchAnnotation {
                                            id: am.id.clone(),
                                            patch: json!({ "text": trimmed }),
                                        });
                                    }
                                    keep_open = false;
                                }
                                if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                    keep_open = false;
                                }
                                if am.is_sent
                                    && button(ui, &theme, "Resolve", Tone::Ok, None).clicked()
                                {
                                    if let Some(c) = &mut self.canvas
                                        && let Some(anns) = &mut c.annotations
                                        && let Some(a) = anns.iter_mut().find(|x| x.id == am.id)
                                    {
                                        a.status = AnnotationStatus::Resolved;
                                    }
                                    self.client.send(BackendCommand::PatchAnnotation {
                                        id: am.id.clone(),
                                        patch: json!({ "status": "resolved" }),
                                    });
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });

        if keep_open {
            self.annot_modal = Some(am);
        }
    }

    fn render_send_annots_modal(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.send_annots_modal = None;
            return;
        }
        let Some(mut sm) = self.send_annots_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;

        egui::Area::new(Id::unique("send_annots_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(420.0);
                        ui.horizontal(|ui| {
                            badge(ui, &theme, "SEND", Tone::Warn);
                            small_label(ui, &theme, &sm.summary);
                        });
                        ui.add_space(6.0);
                        text_area(
                            ui,
                            &theme,
                            &mut sm.message,
                            "Optional note for your agent…",
                            3,
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                keep_open = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "Send", Tone::Accent, None).clicked() {
                                    self.client.send(BackendCommand::SendAnnotations {
                                        canvas_id: self.canvas_id.clone(),
                                        message: sm.message.trim().to_owned(),
                                    });
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });
        if keep_open {
            self.send_annots_modal = Some(sm);
        }
    }

    fn render_new_canvas_modal(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.new_canvas_modal = None;
            return;
        }
        let Some(mut nm) = self.new_canvas_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;
        let modes = ["board", "diagram", "ui", "uml"];

        egui::Area::new(Id::unique("new_canvas_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(380.0);
                        aether_components::heading(ui, &theme, "New Canvas");
                        ui.add_space(6.0);
                        text_input(ui, &theme, &mut nm.name, "Canvas name…");
                        ui.add_space(6.0);
                        segmented(ui, &theme, &modes, &mut nm.mode_idx);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                keep_open = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "Create", Tone::Accent, None).clicked() {
                                    let name = if nm.name.trim().is_empty() {
                                        "Untitled".to_owned()
                                    } else {
                                        nm.name.trim().to_owned()
                                    };
                                    self.client.send(BackendCommand::CreateCanvas {
                                        name,
                                        mode: modes[nm.mode_idx].to_owned(),
                                        session: self.session.clone(),
                                        parent_canvas_id: None,
                                        link_from_node_id: None,
                                    });
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });
        if keep_open {
            self.new_canvas_modal = Some(nm);
        }
    }

    fn render_related_modal(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.related_modal = None;
            return;
        }
        let Some(mut rm) = self.related_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;
        let linked: HashSet<String> = self
            .canvas
            .as_ref()
            .and_then(|c| c.links.as_deref())
            .map_or_default(|links| links.iter().cloned().collect());

        egui::Area::new(Id::unique("related_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            badge(ui, &theme, "RELATED", Tone::Info);
                            text_input(ui, &theme, &mut rm.query, "Search canvases…");
                            if button(ui, &theme, "Done", Tone::Accent, None).clicked() {
                                keep_open = false;
                            }
                        });
                        ui.add_space(6.0);
                        let q = rm.query.trim().to_ascii_lowercase();
                        egui::ScrollArea::vertical()
                            .id_salt("related_list")
                            .max_height(280.0)
                            .show(ui, |ui| {
                                for c in &self.canvases {
                                    if c.id == self.canvas_id {
                                        continue;
                                    }
                                    if !q.is_empty()
                                        && !c.name.to_ascii_lowercase().contains(&q)
                                        && !c.id.to_ascii_lowercase().contains(&q)
                                    {
                                        continue;
                                    }
                                    let is_linked = linked.contains(&c.id);
                                    let lbl = format!(
                                        "{} {} {} ({})",
                                        if is_linked { "✓" } else { "○" },
                                        mode_icon(c.mode),
                                        c.name,
                                        c.nodes
                                    );
                                    if aether_components::nav_item(ui, &theme, is_linked, lbl) {
                                        self.client.send(BackendCommand::ToggleCanvasLink {
                                            canvas_id: self.canvas_id.clone(),
                                            other_id: c.id.clone(),
                                            link: !is_linked,
                                        });
                                    }
                                }
                            });
                    });
            });
        if keep_open {
            self.related_modal = Some(rm);
        }
    }

    fn render_code_modal(&mut self, ctx: &egui::Context, now_secs: f64) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.code_modal = None;
            return;
        }
        let Some(mut cm) = self.code_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;

        egui::Area::new(Id::unique("uml_code_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(680.0);
                        ui.horizontal(|ui| {
                            badge(ui, &theme, "CODE", Tone::Highlight);
                            small_label(ui, &theme, &cm.meta);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if aether_components::pill_button(
                                    ui,
                                    &theme,
                                    "Python",
                                    cm.lang == "python",
                                    Tone::Accent,
                                )
                                .clicked()
                                {
                                    self.client.send(BackendCommand::GenerateUmlCode {
                                        canvas_id: self.canvas_id.clone(),
                                        lang: "python".to_owned(),
                                    });
                                }
                                if aether_components::pill_button(
                                    ui,
                                    &theme,
                                    "TypeScript",
                                    cm.lang == "typescript",
                                    Tone::Accent,
                                )
                                .clicked()
                                {
                                    self.client.send(BackendCommand::GenerateUmlCode {
                                        canvas_id: self.canvas_id.clone(),
                                        lang: "typescript".to_owned(),
                                    });
                                }
                            });
                        });
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .id_salt("uml_code_scroll")
                            .max_height(380.0)
                            .show(ui, |ui| {
                                aether_components::code_block(ui, &theme, &cm.lang, &cm.code);
                            });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, &theme, "Copy", Tone::Neutral, None).clicked() {
                                ctx.copy_text(cm.code.clone());
                                self.toasts
                                    .push(now_secs, "Code copied.", Tone::Ok, None);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if button(ui, &theme, "Close", Tone::Accent, None).clicked() {
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });
        let _ = &mut cm.code;
        if keep_open {
            self.code_modal = Some(cm);
        }
    }

    fn render_bundle_modal(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.bundle_modal = None;
            return;
        }
        let Some(mut bm) = self.bundle_modal.take() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;
        let mut keep_open = true;

        egui::Area::new(Id::unique("bundle_path_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        aether_components::heading(
                            ui,
                            &theme,
                            if bm.is_export {
                                "Export canvas"
                            } else {
                                "Import .acanvas bundle"
                            },
                        );
                        ui.add_space(6.0);
                        if bm.is_export && self.mode != canvas_core::CanvasMode::Ui {
                            let before = bm.html;
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut bm.html, false, "Bundle (.acanvas)");
                                ui.selectable_value(&mut bm.html, true, "Offline viewer (.html)");
                            });
                            if bm.html != before && !bm.path.trim().is_empty() {
                                bm.path = PathBuf::from(&bm.path)
                                    .with_extension(if bm.html { "html" } else { "acanvas" })
                                    .display().to_string();
                            }
                            if bm.html {
                                small_label(ui,&theme,"Includes linked canvases and snapshots · excludes UI mode");
                            }
                        }
                        text_input(ui, &theme, &mut bm.path, "File path…");
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                keep_open = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let action_lbl = if bm.is_export { "Save" } else { "Load" };
                                if button(ui, &theme, action_lbl, Tone::Accent, None).clicked()
                                    && !bm.path.trim().is_empty()
                                {
                                    let p = PathBuf::from(bm.path.trim());
                                    if bm.is_export {
                                        self.client.send(BackendCommand::SaveBundle {
                                            canvas_id: self.canvas_id.clone(),
                                            html: bm.html,
                                            dest: p,
                                        });
                                    } else {
                                        self.client.send(BackendCommand::LoadBundle {
                                            path: p,
                                            session: self.session.clone(),
                                        });
                                    }
                                    keep_open = false;
                                }
                            });
                        });
                    });
            });
        if keep_open {
            self.bundle_modal = Some(bm);
        }
    }

    fn render_confirm_modals(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.confirm_delete_node = None;
            self.confirm_delete_canvas = false;
            return;
        }
        let theme = self.theme.clone();
        let p = theme.palette;

        if let Some(nid) = self.confirm_delete_node.clone() {
            let title = self
                .canvas
                .as_ref()
                .and_then(|c| c.nodes.iter().find(|n| n.id == nid))
                .map_or_else(|| nid.clone(), |n| n.title.clone());
            egui::Area::new(Id::unique("confirm_del_node"))
                .order(Order::Tooltip)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border_strong))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(320.0);
                            aether_components::heading(ui, &theme, format!("Delete “{title}”?"));
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                    self.confirm_delete_node = None;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if button(ui, &theme, "Delete", Tone::Err, None).clicked() {
                                            if let Some(c) = &mut self.canvas {
                                                c.nodes.retain(|n| n.id != nid);
                                                c.edges
                                                    .retain(|e| e.from != nid && e.to != nid);
                                            }
                                            if self.selected_node.as_deref() == Some(&nid) {
                                                self.selected_node = None;
                                            }
                                            self.history.push(
                                                format!("deleting “{title}”"),
                                                UndoOp::DeleteNode {
                                                    node_id: nid.clone(),
                                                },
                                            );
                                            self.client.send(BackendCommand::DeleteNode {
                                                node_id: nid,
                                            });
                                            self.confirm_delete_node = None;
                                        }
                                    },
                                );
                            });
                        });
                });
        }

        if self.confirm_delete_canvas {
            egui::Area::new(Id::unique("confirm_del_canvas"))
                .order(Order::Tooltip)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border_strong))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(340.0);
                            aether_components::heading(
                                ui,
                                &theme,
                                format!("Delete canvas “{}”?", self.canvas_id),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if button(ui, &theme, "Cancel", Tone::Neutral, None).clicked() {
                                    self.confirm_delete_canvas = false;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if button(ui, &theme, "Delete", Tone::Err, None).clicked() {
                                            self.client.send(BackendCommand::DeleteCanvas {
                                                canvas_id: self.canvas_id.clone(),
                                            });
                                            self.confirm_delete_canvas = false;
                                        }
                                    },
                                );
                            });
                        });
                });
        }
    }
}
