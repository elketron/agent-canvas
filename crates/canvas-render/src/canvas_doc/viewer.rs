//! Portable presentation scenes and self-contained Lua workspaces.

use super::{CANVAS_CSS, esc_html, render_annotations, render_nodes_and_edges, render_uml};
use crate::{HeadlessRenderer, Result};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use canvas_core::{Canvas, CanvasMode, NodeKind, UmlModel, model::UmlSequence};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt::Write as _};

impl HeadlessRenderer {
    /// Compose one offline viewer, loading the Lua runtime only for interactive exports.
    ///
    /// # Errors
    /// Returns a render error if a required board snapshot cannot be produced.
    pub async fn export_html(&self, canvases: &[Canvas]) -> Result<String> {
        let mut scenes = Vec::new();
        let mut assets = None;
        for canvas in canvases {
            let has_apps = canvas.nodes.iter().any(|n| n.kind == NodeKind::Ui);
            let workspace = if canvas.mode() == CanvasMode::Ui || has_apps {
                if assets.is_none() {
                    assets = Some(workspace_assets().await?);
                }
                let app = self.workspace_scene(canvas).await?;
                if canvas.mode() == CanvasMode::Ui
                    || canvas.nodes.iter().all(|n| n.kind == NodeKind::Ui)
                {
                    scenes.push(app);
                    continue;
                }
                Some(app)
            } else {
                None
            };
            if canvas.mode() == CanvasMode::Uml
                && let Some(model) = &canvas.uml
            {
                uml_scenes(&mut scenes, canvas, model);
                scenes.extend(workspace);
                continue;
            }
            let mut board = canvas.clone();
            board.nodes.retain(|n| n.kind != NodeKind::Ui);
            let mut snapshots = HashMap::new();
            let mut links = HashMap::new();
            for node in &board.nodes {
                if matches!(node.kind, NodeKind::Html | NodeKind::Diagram) {
                    let snapshot = self.render_node_snapshot(node, 2).await?;
                    snapshots.insert(node.id.clone(), STANDARD.encode(snapshot.png));
                }
                if let Some(target) = &node.sub_canvas_id {
                    links.insert(&node.id, target);
                }
            }
            let mut html = String::new();
            render_nodes_and_edges(&mut html, &board, &snapshots);
            render_annotations(&mut html, &board);
            let scene = json!({"id":board.id,"name":board.name,"html":html,
                "links":links,"flows":board.flows});
            scenes.push(scene);
            scenes.extend(workspace);
        }
        let data = Value::Array(scenes).to_string().replace('<', "\\u003c");
        let wasm = STANDARD.encode(include_bytes!("../../viewer/runtime.wasm"));
        let template = include_str!("../../viewer/index.html")
            .replace("/*CANVAS_CSS*/", CANVAS_CSS)
            .replace("WASM_BYTES", &wasm);
        let mut html = String::new();
        let (head, rest) = template
            .split_once("<!--WORKSPACE_ASSETS-->")
            .unwrap_or_default();
        html.push_str(head);
        if let Some(assets) = assets {
            html.push_str(&assets);
        }
        html.push_str(&rest.replace("SCENE_DATA", &data));
        Ok(html)
    }

    async fn workspace_scene(&self, source: &Canvas) -> Result<Value> {
        let mut images = HashMap::new();
        let mut nodes = Vec::new();
        let mixed = source.mode() != CanvasMode::Ui;
        for n in &source.nodes {
            if mixed && n.kind != NodeKind::Ui {
                continue;
            }
            let snapshot = matches!(n.kind, NodeKind::Html | NodeKind::Diagram);
            if snapshot {
                let image = self.render_node_snapshot(n, 2).await?;
                images.insert(&n.id, STANDARD.encode(image.png));
            }
            // Never embed node histories, session metadata or HTML source.
            nodes.push(json!({
                "id":n.id, "type":n.kind, "title":n.title, "rev":n.rev,
                "content":if snapshot {""} else {&n.content},
                "state":n.state, "color":n.color, "x":n.x,"y":n.y,"w":n.w,"h":n.h
            }));
        }
        let name = if mixed {
            format!("{} · Apps", source.name)
        } else {
            source.name.clone()
        };
        let canvas = json!({
                "id":source.id,"name":name,"mode":"ui","nodes":nodes,"edges":[],
                "layout":source.layout,"shared":source.shared,"sharedRev":source.shared_rev,
                "createdAt":"","updatedAt":""
        });
        let version = hex::encode(Sha256::digest(canvas.to_string()));
        Ok(json!({
            "id":source.id,"name":name,"version":version,
            "workspace":{"images":images,"canvas":canvas}
        }))
    }
}

async fn workspace_assets() -> Result<String> {
    let exe = std::env::current_exe()?;
    let dir = std::env::var_os("CANVAS_WEB_DIR").map(std::path::PathBuf::from)
        .or_else(|| ["offline","web"].iter().map(|name|exe.with_file_name(name))
            .find(|dir|dir.join("canvas_ui_bg.wasm").is_file()))
        .ok_or_else(||std::io::Error::new(std::io::ErrorKind::NotFound,
            "Interactive HTML export needs the packaged runtime. Build scripts/build-web.sh and set CANVAS_WEB_DIR to target/web."))?;
    let wasm = tokio::fs::read(dir.join("canvas_ui_bg.wasm")).await?;
    let js = tokio::fs::read(dir.join("canvas_ui.js")).await?;
    let adapter = tokio::fs::read(dir.join("wasi.js")).await?;
    let mut assets = format!(
        r#"<script type="importmap">{{"imports":{{
        "wasi_snapshot_preview1":"data:text/javascript;base64,{}",
        "canvas-editor":"data:text/javascript;base64,{}"
    }}}}</script><script type="application/octet-stream" id="ui-wasm">"#,
        STANDARD.encode(adapter),
        STANDARD.encode(js)
    );
    STANDARD.encode_string(wasm, &mut assets);
    assets.push_str("</script>");
    Ok(assets)
}

fn uml_scenes(scenes: &mut Vec<Value>, canvas: &Canvas, model: &UmlModel) {
    let mut add = |name: &str, mut html: String| {
        render_annotations(&mut html, canvas);
        scenes.push(json!({"id":canvas.id, "name":format!("{} · {name}",canvas.name),"html":html}));
    };
    if !model.classes.is_empty() || (model.states.is_empty() && model.sequences.is_empty()) {
        let mut html = String::new();
        render_uml(&mut html, model);
        add("Classes", html);
    }
    let machines: std::collections::BTreeSet<_> =
        model.states.iter().map(|s| &s.class_id).collect();
    for machine in machines {
        let mut html = String::from(r#"<svg class="overlay" width="1" height="1">"#);
        let states: HashMap<_, _> = model
            .states
            .iter()
            .filter(|s| &s.class_id == machine)
            .map(|s| (&s.id, s))
            .collect();
        for edge in &model.transitions {
            let (Some(a), Some(b)) = (states.get(&edge.from), states.get(&edge.to)) else {
                continue;
            };
            let label = format!(
                "{}{}{}",
                edge.event.as_deref().unwrap_or(""),
                edge.guard
                    .as_ref()
                    .map_or_else(String::new, |g| format!(" [{g}]")),
                edge.action
                    .as_ref()
                    .map_or_else(String::new, |s| format!(" / {s}"))
            );
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let t = (dx.abs() / 104.).max(dy.abs() / 50.).max(1.).recip();
            arrow(
                &mut html,
                (a.x + 100., a.y + 46.),
                (b.x + 100. - dx * t, b.y + 46. - dy * t),
                &label,
                false,
            );
        }
        html.push_str("</svg>");
        for s in model.states.iter().filter(|s| &s.class_id == machine) {
            let prefix = if s.initial {
                "● "
            } else if s.r#final {
                "◉ "
            } else {
                ""
            };
            let _ = write!(
                html,
                r#"<div class="uml-box" style="left:{}px;top:{}px;width:200px;min-height:92px"><div class="uml-hdr">{prefix}{}</div>"#,
                s.x,
                s.y,
                esc_html(&s.name)
            );
            for (key, value) in [("entry", &s.entry), ("do", &s.r#do), ("exit", &s.exit)] {
                if let Some(v) = value {
                    let _ = write!(
                        html,
                        r#"<div class="uml-sec">{key} / {}</div>"#,
                        esc_html(v)
                    );
                }
            }
            html.push_str("</div>");
        }
        let name = machine
            .as_ref()
            .and_then(|id| model.classes.iter().find(|c| c.id == *id))
            .map_or_else(|| "States".to_owned(), |c| format!("States · {}", c.name));
        add(&name, html);
    }
    for seq in &model.sequences {
        add(&seq.name, sequence(seq));
    }
}

fn arrow(out: &mut String, (x, y): (f64, f64), (u, v): (f64, f64), label: &str, dashed: bool) {
    let dash = if dashed { "6 4" } else { "none" };
    let angle = (v - y).atan2(u - x).to_degrees();
    let _ = write!(
        out,
        r#"<line x1="{x}" y1="{y}" x2="{u}" y2="{v}" stroke="mediumpurple" stroke-width="2" stroke-dasharray="{dash}"/><path transform="translate({u} {v}) rotate({angle})" d="M0 0L-10 -5V5Z" fill="mediumpurple"/><text x="{}" y="{}" text-anchor="middle" fill="white">{}</text>"#,
        x.midpoint(u),
        y.midpoint(v) - 7.,
        esc_html(label)
    );
}

#[allow(clippy::cast_precision_loss)]
fn sequence(seq: &UmlSequence) -> String {
    let mut out = String::from(r#"<svg class="overlay" width="1" height="1">"#);
    let bottom = 120 + seq.messages.len() * 64;
    let width = seq.lifelines.len() * 240;
    let mut xs = HashMap::new();
    for (i, line) in seq.lifelines.iter().enumerate() {
        let x = 120 + i * 240;
        xs.insert(&line.id, x as f64);
        let _ = write!(
            out,
            r#"<text x="{x}" y="24" fill="white" text-anchor="middle">{}</text><line x1="{x}" x2="{x}" y1="40" y2="{bottom}" stroke="gray" stroke-dasharray="6 4"/>"#,
            esc_html(&line.name)
        );
    }
    for f in &seq.fragments {
        let y = 56 + f.from.min(seq.messages.len()) * 64;
        let h = (1 + f.to.saturating_sub(f.from).min(seq.messages.len())) * 64;
        let _ = write!(
            out,
            r#"<rect x="0" y="{y}" width="{width}" height="{h}" stroke="gray" fill="none"/><text x="8" y="{}" fill="silver">{:?} [{}]</text>"#,
            y + 15,
            f.kind,
            esc_html(&f.guard)
        );
    }
    for (i, m) in seq.messages.iter().enumerate() {
        if let (Some(&x), Some(&u)) = (xs.get(&m.from), xs.get(&m.to)) {
            let y = 104. + i as f64 * 64.;
            arrow(
                &mut out,
                (x, y),
                (u, y),
                &m.name,
                m.kind == canvas_core::UmlMessageKind::Return,
            );
        }
    }
    out.push_str("</svg>");
    out
}
