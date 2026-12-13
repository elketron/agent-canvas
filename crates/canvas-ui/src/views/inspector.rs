//! Right-hand Inspector Drawer for Diagram and UML modes.

use std::collections::{HashMap, HashSet};

use aether_components::{
    Tone, Weight, badge, button, hairline, heading, markdown_view, pill_button, scroll_pane,
    section_label, small_label,
};
use canvas_core::{CanvasMode, Node, NodeKind};
use egui::{Frame, Margin, Stroke};
use serde_json::json;

use crate::app_view::CanvasAppView;
use crate::client::BackendCommand;
use crate::values::HexColor;
use crate::views::chrome::{Icon, icon_button};

impl CanvasAppView {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn render_inspector(&mut self, ui: &mut egui::Ui, now_secs: f64) {
        let p = self.theme.palette;
        let theme = self.theme.clone();
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                if self.mode == CanvasMode::Uml {
                    self.render_uml_inspector(ui, now_secs);
                    return;
                }
                let Some(sel_id) = self.selected_node.clone() else {
                    return;
                };
                let Some(canvas) = self.canvas.clone() else {
                    return;
                };
                let by_id: HashMap<&str, &Node> =
                    canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
                let Some(n) = by_id.get(sel_id.as_str()).copied() else {
                    return;
                };

                let accent = HexColor::parse_or(n.color.as_deref(), p.accent_soft).color();
                let badge_txt = match n.kind {
                    NodeKind::Card => n.group.as_deref().unwrap_or("node"),
                    NodeKind::Group => n.group.as_deref().unwrap_or("subgraph"),
                    other => other.label(),
                };

                ui.horizontal(|ui| {
                    badge(ui, &theme, badge_txt, Tone::Accent);
                    let meta_str = n
                        .meta
                        .as_deref()
                        .map_or_else(|| n.id.clone(), |m| format!("{m} · {}", n.id));
                    small_label(ui, &theme, meta_str);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, &theme, Icon::Close, "Close inspector").clicked() {
                            self.selected_node = None;
                            self.report_viewer_focus();
                        }
                        if icon_button(ui, &theme, Icon::Pencil, "Edit source / versions")
                            .clicked()
                        {
                            self.open_editor(&n.id);
                        }
                        if button(ui, &theme, "◎", Tone::Neutral, None)
                            .on_hover_text("Zoom to node")
                            .clicked()
                        {
                            self.focus_node(&n.id, now_secs);
                        }
                    });
                });

                ui.add_space(6.0);
                heading(ui, &theme, &n.title);
                if let Some(sub) = &n.subtitle
                    && !sub.is_empty()
                {
                    small_label(ui, &theme, sub);
                }
                let _ = accent;
                hairline(ui, &theme);

                scroll_pane(ui, ("inspector_scroll", &n.id), |ui| {
                    // Quick subgraph actions
                    ui.horizontal_wrapped(|ui| {
                        if let Some(sub_id) = &n.sub_canvas_id {
                            if pill_button(ui, &theme, "◈ Enter Subgraph ›", true, Tone::Accent)
                                .clicked()
                            {
                                self.open_sub_canvas(sub_id, Some(n.id.clone()));
                            }
                        } else if matches!(n.kind, NodeKind::Card | NodeKind::Group)
                            && pill_button(ui, &theme, "+ Create Subgraph", false, Tone::Neutral)
                                .clicked()
                        {
                            self.client.send(BackendCommand::CreateCanvas {
                                name: n.title.clone(),
                                mode: "diagram".to_owned(),
                                session: self.session.clone(),
                                parent_canvas_id: Some(canvas.id.clone()),
                                link_from_node_id: Some(n.id.clone()),
                            });
                        }

                        if n.kind == NodeKind::Group {
                            let lbl = if n.collapsed == Some(true) {
                                "▸ Expand Group"
                            } else {
                                "▾ Collapse Group"
                            };
                            if pill_button(ui, &theme, lbl, false, Tone::Neutral).clicked() {
                                let next = n.collapsed != Some(true);
                                self.client.send(BackendCommand::PatchNode {
                                    node_id: n.id.clone(),
                                    patch: json!({ "collapsed": next }),
                                    refresh_canvas: true,
                                });
                            }
                        }

                        if let Some(pid) = &n.parent_id
                            && let Some(parent) = by_id.get(pid.as_str())
                            && pill_button(
                                ui,
                                &theme,
                                &format!("↑ In {}", parent.title),
                                false,
                                Tone::Info,
                            )
                            .clicked()
                        {
                            self.focus_node(&parent.id, now_secs);
                        }
                    });

                    // Group members
                    if n.kind == NodeKind::Group {
                        let members: Vec<(String, String)> = self
                            .descendants_of(&n.id)
                            .into_iter()
                            .map(|m| (m.id.clone(), m.title.clone()))
                            .collect();
                        section_label(ui, &theme, format!("Contained Nodes ({})", members.len()));
                        if members.is_empty() {
                            small_label(ui, &theme, "No member nodes assigned yet.");
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                for (mid, mtitle) in &members {
                                    if pill_button(ui, &theme, mtitle, false, Tone::Neutral)
                                        .clicked()
                                    {
                                        self.focus_node(mid, now_secs);
                                    }
                                }
                            });
                        }
                    }

                    // Incoming / Outgoing edges
                    let mut member_set = HashSet::from([n.id.as_str()]);
                    if n.kind == NodeKind::Group {
                        for d in self.descendants_of(&n.id) {
                            member_set.insert(d.id.as_str());
                        }
                    }
                    let incoming: Vec<_> = canvas
                        .edges
                        .iter()
                        .filter(|e| {
                            member_set.contains(e.to.as_str())
                                && !member_set.contains(e.from.as_str())
                                && by_id.contains_key(e.from.as_str())
                        })
                        .collect();
                    let outgoing: Vec<_> = canvas
                        .edges
                        .iter()
                        .filter(|e| {
                            member_set.contains(e.from.as_str())
                                && !member_set.contains(e.to.as_str())
                                && by_id.contains_key(e.to.as_str())
                        })
                        .collect();

                    if !incoming.is_empty() {
                        section_label(ui, &theme, format!("Incoming ({})", incoming.len()));
                        ui.horizontal_wrapped(|ui| {
                            for e in incoming {
                                if let Some(src) = by_id.get(e.from.as_str()) {
                                    let lbl = e.label.as_deref().map_or_else(
                                        || format!("← {}", src.title),
                                        |l| format!("← {} · {l}", src.title),
                                    );
                                    if pill_button(ui, &theme, &lbl, false, Tone::Info).clicked() {
                                        self.focus_node(&src.id, now_secs);
                                    }
                                }
                            }
                        });
                    }
                    if !outgoing.is_empty() {
                        section_label(ui, &theme, format!("Outgoing ({})", outgoing.len()));
                        ui.horizontal_wrapped(|ui| {
                            for e in outgoing {
                                if let Some(dst) = by_id.get(e.to.as_str()) {
                                    let lbl = e.label.as_deref().map_or_else(
                                        || format!("→ {}", dst.title),
                                        |l| format!("→ {} · {l}", dst.title),
                                    );
                                    if pill_button(ui, &theme, &lbl, false, Tone::Info).clicked() {
                                        self.focus_node(&dst.id, now_secs);
                                    }
                                }
                            }
                        });
                    }

                    if !n.content.trim().is_empty() {
                        section_label(
                            ui,
                            &theme,
                            match n.kind {
                                NodeKind::Diagram => "Mermaid Source",
                                NodeKind::Html => "HTML Source",
                                NodeKind::Ui => "Lua Source",
                                _ => "Details",
                            },
                        );
                        if matches!(n.kind, NodeKind::Diagram | NodeKind::Html | NodeKind::Ui) {
                            aether_components::code_block(ui, &theme, n.kind.label(), &n.content);
                        } else {
                            markdown_view(ui, &theme, &n.content);
                        }
                    }
                });
            });
    }

    #[allow(clippy::too_many_lines, clippy::many_single_char_names)]
    fn render_uml_inspector(&mut self, ui: &mut egui::Ui, now_secs: f64) {
        let Some(sel) = self.uml_sel.clone() else {
            return;
        };
        let Some(c) = &self.canvas else {
            return;
        };
        let Some(m) = c.uml.as_ref() else {
            return;
        };
        let theme = self.theme.clone();
        let p = theme.palette;

        let mut badge_txt = sel.kind.clone();
        let mut title = String::new();
        let mut sub = String::new();
        let mut sections: Vec<(String, Vec<String>)> = Vec::new();

        match sel.kind.as_str() {
            "class" => {
                if let Some(cls) = m.classes.iter().find(|x| x.id == sel.id) {
                    badge_txt = format!("{:?}", cls.kind).to_ascii_lowercase();
                    title.clone_from(&cls.name);
                    if let Some(st) = &cls.stereotype {
                        sub = format!("«{st}»");
                    }
                    let attrs: Vec<String> = cls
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
                    let ops: Vec<String> = cls
                        .operations
                        .iter()
                        .map(|o| {
                            let params: Vec<String> = o
                                .params
                                .iter()
                                .map(|pr| {
                                    format!(
                                        "{}{}: {}",
                                        pr.name,
                                        if pr.optional == Some(true) { "?" } else { "" },
                                        pr.r#type
                                    )
                                })
                                .collect();
                            format!("{} {}({}): {}", o.visibility, o.name, params.join(", "), o.returns)
                        })
                        .collect();
                    let rels: Vec<String> = m
                        .relations
                        .iter()
                        .filter(|r| r.from == cls.id || r.to == cls.id)
                        .map(|r| {
                            let other_id = if r.from == cls.id { &r.to } else { &r.from };
                            let other = m
                                .classes
                                .iter()
                                .find(|x| x.id == *other_id)
                                .map_or("?", |x| x.name.as_str());
                            let arrow = if r.from == cls.id { "→" } else { "←" };
                            format!("{arrow} {other} · {:?}", r.kind)
                        })
                        .collect();
                    if !attrs.is_empty() {
                        sections.push(("Attributes".to_owned(), attrs));
                    }
                    if !ops.is_empty() {
                        sections.push(("Operations".to_owned(), ops));
                    }
                    if !cls.values.is_empty() {
                        sections.push(("Enum Values".to_owned(), cls.values.clone()));
                    }
                    if !rels.is_empty() {
                        sections.push(("Relations".to_owned(), rels));
                    }
                }
            }
            "state" => {
                if let Some(st) = m.states.iter().find(|x| x.id == sel.id) {
                    title.clone_from(&st.name);
                    let mut flags = Vec::new();
                    if st.initial {
                        flags.push("initial");
                    }
                    if st.r#final {
                        flags.push("final");
                    }
                    sub = flags.join(" · ");
                    let mut acts = Vec::new();
                    if let Some(e) = &st.entry {
                        acts.push(format!("entry / {e}"));
                    }
                    if let Some(d) = &st.r#do {
                        acts.push(format!("do / {d}"));
                    }
                    if let Some(x) = &st.exit {
                        acts.push(format!("exit / {x}"));
                    }
                    if !acts.is_empty() {
                        sections.push(("Actions".to_owned(), acts));
                    }
                }
            }
            "relation" => {
                if let Some(r) = m.relations.iter().find(|x| x.id == sel.id) {
                    badge_txt = format!("{:?}", r.kind).to_ascii_lowercase();
                    let a = m.classes.iter().find(|x| x.id == r.from).map_or("?", |x| x.name.as_str());
                    let b = m.classes.iter().find(|x| x.id == r.to).map_or("?", |x| x.name.as_str());
                    title = format!("{a} → {b}");
                    sub = r.name.clone().unwrap_or_default();
                }
            }
            _ => {}
        }

        ui.horizontal(|ui| {
            badge(ui, &theme, &badge_txt, Tone::Highlight);
            small_label(ui, &theme, &sel.id);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, &theme, "✕", Tone::Neutral, None).clicked() {
                    self.uml_sel = None;
                }
                if button(ui, &theme, "◎", Tone::Neutral, None).clicked() {
                    self.fit_all(true, now_secs);
                }
            });
        });
        ui.add_space(6.0);
        heading(ui, &theme, &title);
        if !sub.is_empty() {
            small_label(ui, &theme, &sub);
        }
        hairline(ui, &theme);

        scroll_pane(ui, ("uml_ins", &sel.id), |ui| {
            for (hdr, items) in sections {
                section_label(ui, &theme, format!("{hdr} ({})", items.len()));
                for item in items {
                    ui.label(
                        egui::RichText::new(item)
                            .font(Weight::Regular.font(theme.type_scale.body))
                            .color(p.fg),
                    );
                }
            }
        });
    }
}
