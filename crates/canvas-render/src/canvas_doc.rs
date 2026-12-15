//! Self-contained HTML+SVG canvas compositor for headless screenshots (no `public/` web UI required).

use std::collections::HashMap;
use std::fmt::Write as _;

use canvas_core::{
    Annotation, AnnotationKind, AnnotationStatus, Canvas, CanvasMode, Node, NodeKind, UmlClass,
    UmlClassKind, UmlModel, UmlRelationKind,
};

use crate::types::WorldBox;

mod viewer;

const CANVAS_CSS: &str = r"
  * { box-sizing: border-box; }
  .world {
    position: absolute;
    left: 0;
    top: 0;
    transform-origin: 0 0;
  }
  .node {
    position: absolute;
    background: #171718;
    border: 1px solid #2a2a2c;
    border-radius: 6px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-shadow: 0 8px 24px rgba(0,0,0,0.45);
  }
  .node-group {
    background: rgba(23,23,24,0.55);
    border-style: dashed;
    border-width: 1.5px;
  }
  .node-hdr {
    height: 30px;
    padding: 0 10px;
    background: #131315;
    border-bottom: 1px solid #222224;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
  }
  .node-title {
    font-weight: 600;
    color: #d8d6cc;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 12px;
  }
  .node-tag {
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: #8a82cc;
    background: #12111a;
    border: 1px solid #2a2740;
    border-radius: 4px;
    padding: 1px 6px;
    flex-shrink: 0;
  }
  .node-body {
    flex: 1;
    overflow: hidden;
    position: relative;
  }
  .node-img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    background: #0e0e0f;
  }
  .node-text {
    margin: 0;
    padding: 12px;
    white-space: pre-wrap;
    word-break: break-word;
    line-height: 1.5;
    font-size: 12px;
    color: #c2c0b6;
  }
  .card-body {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .node-card .node-hdr { height:26px; }
  .node-card .card-body { padding:8px 10px; gap:4px; overflow-wrap:anywhere; }
  .card-sub { color:#c2c0b6; font-size:12px; line-height:1.3; }
  .card-meta { color:#999791; font-size:11px; }
  .node-card:not(.focus) .card-body { height:100%; }
  .node-card:not(.focus) .card-sub {
    display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical; overflow:hidden;
  }
  .node-card:not(.focus) .card-meta {
    flex:none; margin-top:auto; overflow:hidden; white-space:nowrap; text-overflow:ellipsis;
  }
  .node-card:not(.focus) .node-text { display:none; }
  .uml-box {
    position: absolute;
    width: 240px;
    background: #171718;
    border: 1px solid #4e46a0;
    border-radius: 6px;
    overflow: hidden;
  }
  .uml-hdr {
    background: #12111a;
    padding: 8px 10px;
    border-bottom: 1px solid #2a2740;
    text-align: center;
  }
  .uml-stereo { font-size: 10px; color: #8a82cc; }
  .uml-name { font-weight: 700; color: #d8d6cc; font-size: 13px; }
  .uml-sec {
    padding: 6px 10px;
    border-bottom: 1px solid #222224;
    font-size: 11px;
    line-height: 1.45;
  }
  .uml-sec:last-child { border-bottom: none; }
  .overlay {
    position: absolute;
    left: 0;
    top: 0;
    overflow: visible;
    pointer-events: none;
  }
  .ann-pin {
    position: absolute;
    transform: translate(-12px, -12px);
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }
  .ann-dot {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    color: #0e0e0f;
    font-weight: 700;
    font-size: 12px;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 2px 8px rgba(0,0,0,0.6);
    flex-shrink: 0;
  }
  .ann-bubble {
    background: #131315;
    border: 1px solid #2a2a2c;
    border-radius: 6px;
    padding: 4px 8px;
    width: max-content;
    max-width: 240px;
    font-size: 11px;
    color: #d8d6cc;
    box-shadow: 0 4px 12px rgba(0,0,0,0.5);
  }
  .ann-label {
    position: absolute;
    padding: 3px 7px;
    border-radius: 4px;
    background: rgba(14,14,15,0.88);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }
";

/// Build a self-contained HTML document representing `canvas` (or a focused node / world box),
/// embedding pre-rendered PNG snapshots (base64) for `Html` and `Diagram` boards.
#[must_use]
pub(crate) fn build_canvas_document(
    canvas: &Canvas,
    snapshots: &HashMap<String, String>,
    viewport: (u32, u32),
    focus_node: Option<&str>,
    box_rect: Option<WorldBox>,
) -> String {
    let (vp_w, vp_h) = (f64::from(viewport.0.max(1)), f64::from(viewport.1.max(1)));
    let bounds = compute_frame_box(canvas, focus_node, box_rect, vp_w, vp_h);
    let scale = (vp_w / bounds.w.max(1.0))
        .min(vp_h / bounds.h.max(1.0))
        .clamp(0.05, 2.0);
    let tx = (vp_w - bounds.w * scale) * 0.5 - bounds.x * scale;
    let ty = (vp_h - bounds.h * scale) * 0.5 - bounds.y * scale;

    let mut body = String::with_capacity(8192);
    let _ = write!(
        body,
        r#"<div class="world" style="transform:translate({tx:.2}px,{ty:.2}px) scale({scale:.4});">"#
    );

    if canvas.mode == Some(CanvasMode::Uml) && canvas.nodes.is_empty() {
        if let Some(uml) = canvas.uml.as_ref() {
            render_uml(&mut body, uml);
        }
    } else {
        render_nodes_and_edges(&mut body, canvas, snapshots);
        if canvas.mode == Some(CanvasMode::Uml)
            && let Some(uml) = canvas.uml.as_ref()
        {
            render_uml(&mut body, uml);
        }
    }

    render_annotations(&mut body, canvas);
    body.push_str("</div>");

    let title = esc_html(&canvas.name);
    format!(
        r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
  html, body {{
    margin: 0;
    padding: 0;
    width: {w}px;
    height: {h}px;
    overflow: hidden;
    background: #0e0e0f;
    background-image: radial-gradient(rgba(194,192,182,0.12) 1px, transparent 1px);
    background-size: 24px 24px;
    color: #c2c0b6;
    font-family: "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 13px;
  }}
  {CANVAS_CSS}
</style>
</head>
<body>
{body}
</body>
</html>"#,
        w = viewport.0,
        h = viewport.1,
    )
}

fn compute_frame_box(
    canvas: &Canvas,
    focus_node: Option<&str>,
    box_rect: Option<WorldBox>,
    vp_w: f64,
    vp_h: f64,
) -> WorldBox {
    if let Some(b) = box_rect {
        return WorldBox {
            x: b.x,
            y: b.y,
            w: b.w.max(1.0),
            h: b.h.max(1.0),
        };
    }

    if let Some(nid) = focus_node
        && let Some(node) = canvas.nodes.iter().find(|n| n.id == nid)
    {
        let pad = 24.0;
        return WorldBox {
            x: node.x - pad,
            y: node.y - pad,
            w: (node.w + pad * 2.0).max(120.0),
            h: (node.h + pad * 2.0).max(100.0),
        };
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };

    for node in &canvas.nodes {
        include(node.x, node.y);
        include(node.x + node.w.max(80.0), node.y + node.h.max(60.0));
    }

    if canvas.mode == Some(CanvasMode::Uml)
        && let Some(uml) = canvas.uml.as_ref()
    {
        for cls in &uml.classes {
            include(cls.x, cls.y);
            include(cls.x + 240.0, cls.y + estimate_uml_class_height(cls));
        }
        for st in &uml.states {
            include(st.x, st.y);
            include(st.x + 180.0, st.y + 70.0);
        }
    }

    let nodes_by_id: HashMap<&str, &Node> =
        canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    for ann in canvas.annotations.iter().flatten() {
        if ann.status == AnnotationStatus::Resolved {
            continue;
        }
        let (ox, oy) = annotation_origin(ann, &nodes_by_id);
        include(ox, oy);
        match ann.kind {
            AnnotationKind::Rect => include(ox + ann.w, oy + ann.h),
            AnnotationKind::Arrow => include(ox + ann.dx, oy + ann.dy),
            AnnotationKind::Stroke => {
                for &[px, py] in ann.points.as_chunks::<2>().0 {
                    include(ox + px, oy + py);
                }
            }
            AnnotationKind::Pin | AnnotationKind::Text => include(ox + 160.0, oy + 40.0),
        }
    }

    if !min_x.is_finite() || !min_y.is_finite() {
        return WorldBox {
            x: 0.0,
            y: 0.0,
            w: vp_w,
            h: vp_h,
        };
    }

    let pad = 48.0;
    WorldBox {
        x: min_x - pad,
        y: min_y - pad,
        w: (max_x - min_x + pad * 2.0).max(200.0),
        h: (max_y - min_y + pad * 2.0).max(150.0),
    }
}

fn render_nodes_and_edges(
    out: &mut String,
    canvas: &Canvas,
    snapshots: &HashMap<String, String>,
) {
    for node in canvas.nodes.iter().filter(|n| n.kind == NodeKind::Group) {
        render_node(out, node, snapshots);
    }

    if !canvas.edges.is_empty() {
        let by_id: HashMap<&str, &Node> =
            canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        out.push_str(
            r##"<svg class="overlay edges" width="1" height="1"><defs><marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#8a82cc"/></marker></defs>"##,
        );
        for edge in &canvas.edges {
            let (Some(a), Some(b)) =
                (by_id.get(edge.from.as_str()), by_id.get(edge.to.as_str()))
            else {
                continue;
            };
            let (x1, y1, x2, y2) = edge_endpoints(a, b);
            let _ = write!(
                out,
                r##"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="#8a82cc" stroke-width="2" marker-end="url(#arrow)"/>"##
            );
            if let Some(label) = edge.label.as_deref()
                && !label.is_empty()
            {
                let mx = f64::midpoint(x1, x2);
                let my = f64::midpoint(y1, y2) - 6.0;
                let lbl = esc_html(label);
                let _ = write!(
                    out,
                    r##"<text x="{mx:.1}" y="{my:.1}" fill="#c2c0b6" font-size="11" text-anchor="middle">{lbl}</text>"##
                );
            }
        }
        out.push_str("</svg>");
    }

    for node in canvas.nodes.iter().filter(|n| n.kind != NodeKind::Group) {
        render_node(out, node, snapshots);
    }
}

fn edge_endpoints(a: &Node, b: &Node) -> (f64, f64, f64, f64) {
    let acx = a.x + a.w * 0.5;
    let acy = a.y + a.h * 0.5;
    let bcx = b.x + b.w * 0.5;
    let bcy = b.y + b.h * 0.5;
    let dx = bcx - acx;
    let dy = bcy - acy;
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            (a.x + a.w, acy, b.x, bcy)
        } else {
            (a.x, acy, b.x + b.w, bcy)
        }
    } else if dy >= 0.0 {
        (acx, a.y + a.h, bcx, b.y)
    } else {
        (acx, a.y, bcx, b.y + b.h)
    }
}

fn render_node(out: &mut String, node: &Node, snapshots: &HashMap<String, String>) {
    let id = esc_html(&node.id);
    if node.kind == NodeKind::Box {
        let _ = write!(out, r#"<div class="node" data-id="{id}" style="left:{}px;top:{}px;width:{}px;height:{}px;justify-content:center;text-align:center;white-space:pre-wrap;overflow-wrap:anywhere;font-size:15px">{}</div>"#,
            node.x,node.y,node.w,node.h,esc_html(&node.title));
        return;
    }
    let extra_class = match node.kind {
        NodeKind::Group => " node-group",
        NodeKind::Card => " node-card",
        _ => "",
    };
    let border_style = node.color.as_deref().map_or_else(String::new, |c| {
        format!("border-color:{};", esc_html(c))
    });
    let tag = match node.kind {
        NodeKind::Html => "html",
        NodeKind::Diagram => "diagram",
        NodeKind::Note => "note",
        NodeKind::Box => "box",
        NodeKind::Card => node.group.as_deref().unwrap_or("card"),
        NodeKind::Group => "group",
        NodeKind::Ui => "lua ui",
    };

    let _ = write!(
        out,
        r#"<div class="node{extra_class}" data-id="{id}" style="left:{x:.1}px;top:{y:.1}px;width:{w:.1}px;height:{h:.1}px;{border_style}"><div class="node-hdr"><span class="node-title">{title}</span><span class="node-tag">{tag}</span></div><div class="node-body">"#,
        x = node.x,
        y = node.y,
        w = node.w.max(80.0),
        h = node.h.max(60.0),
        title = esc_html(&node.title),
        tag = esc_html(tag),
    );

    match node.kind {
        NodeKind::Html | NodeKind::Diagram => {
            if let Some(b64) = snapshots.get(&node.id) {
                let _ = write!(
                    out,
                    r#"<img class="node-img" src="data:image/png;base64,{b64}"/>"#
                );
            } else {
                let snippet = truncate_chars(&node.content, 400);
                let _ = write!(out, r#"<pre class="node-text">{}</pre>"#, esc_html(snippet));
            }
        }
        NodeKind::Card => {
            out.push_str(r#"<div class="card-body">"#);
            let subtitle = node.subtitle.as_deref().filter(|s| !s.is_empty());
            if let Some(sub) = subtitle.or_else(|| node.content.lines().next()) {
                let class = if subtitle.is_some() { "card-sub" } else { "card-sub preview" };
                let _ = write!(out, r#"<div class="{class}">{}</div>"#, esc_html(sub));
            }
            if let Some(meta) = &node.meta {
                let _ = write!(out, r#"<div class="card-meta">{}</div>"#, esc_html(meta));
            }
            if !node.content.is_empty() {
                let snippet = &node.content;
                let _ = write!(
                    out,
                    r#"<pre class="node-text" style="padding:0">{}</pre>"#,
                    esc_html(snippet)
                );
            }
            out.push_str("</div>");
        }
        NodeKind::Group => {
            if let Some(sub) = &node.subtitle {
                let _ = write!(
                    out,
                    r#"<div class="card-body"><div class="card-sub">{}</div></div>"#,
                    esc_html(sub)
                );
            }
        }
        NodeKind::Box | NodeKind::Note => {
            let snippet = &node.content;
            let _ = write!(out, r#"<pre class="node-text">{}</pre>"#, esc_html(snippet));
        }
        NodeKind::Ui => {
            let state_preview = node
                .state
                .as_ref()
                .and_then(|v| serde_json::to_string_pretty(v).ok())
                .unwrap_or_default();
            if state_preview.is_empty() || state_preview == "{}" {
                let snippet = truncate_chars(&node.content, 600);
                let _ = write!(out, r#"<pre class="node-text">{}</pre>"#, esc_html(snippet));
            } else {
                let snippet = truncate_chars(&state_preview, 600);
                let _ = write!(
                    out,
                    r#"<pre class="node-text">state:\n{}</pre>"#,
                    esc_html(snippet)
                );
            }
        }
    }

    out.push_str("</div></div>");
}

fn render_uml(out: &mut String, uml: &UmlModel) {
    let by_id: HashMap<&str, &UmlClass> =
        uml.classes.iter().map(|c| (c.id.as_str(), c)).collect();

    if !uml.relations.is_empty() {
        out.push_str(r#"<svg class="overlay" width="1" height="1">"#);
        for rel in &uml.relations {
            let (Some(a), Some(b)) =
                (by_id.get(rel.from.as_str()), by_id.get(rel.to.as_str()))
            else {
                continue;
            };
            let x1 = a.x + 120.0;
            let y1 = a.y + estimate_uml_class_height(a) * 0.5;
            let x2 = b.x + 120.0;
            let y2 = b.y + estimate_uml_class_height(b) * 0.5;
            let dash = match rel.kind {
                UmlRelationKind::Realization | UmlRelationKind::Dependency => {
                    r#" stroke-dasharray="6,4""#
                }
                _ => "",
            };
            let _ = write!(
                out,
                r##"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="#8a82cc" stroke-width="1.8"{dash}/>"##
            );
            if let Some(name) = &rel.name {
                let mx = f64::midpoint(x1, x2);
                let my = f64::midpoint(y1, y2) - 6.0;
                let _ = write!(
                    out,
                    r##"<text x="{mx:.1}" y="{my:.1}" fill="#c2c0b6" font-size="11" text-anchor="middle">{}</text>"##,
                    esc_html(name)
                );
            }
        }
        out.push_str("</svg>");
    }

    for cls in &uml.classes {
        render_uml_class(out, cls);
    }
}

fn render_uml_class(out: &mut String, cls: &UmlClass) {
    let _ = write!(
        out,
        r#"<div class="uml-box" style="left:{:.1}px;top:{:.1}px;"><div class="uml-hdr">"#,
        cls.x, cls.y
    );
    let stereo = match (cls.kind, cls.stereotype.as_deref()) {
        (UmlClassKind::Interface, _) => Some("interface"),
        (UmlClassKind::Enum, _) => Some("enumeration"),
        (UmlClassKind::Class, s) => s,
    };
    if let Some(s) = stereo {
        let _ = write!(
            out,
            r#"<div class="uml-stereo">&laquo;{}&raquo;</div>"#,
            esc_html(s)
        );
    }
    let _ = write!(
        out,
        r#"<div class="uml-name">{}</div></div>"#,
        esc_html(&cls.name)
    );
    if !cls.values.is_empty() {
        out.push_str(r#"<div class="uml-sec">"#);
        for v in &cls.values {
            let _ = write!(out, "<div>{}</div>", esc_html(v));
        }
        out.push_str("</div>");
    }
    if !cls.attributes.is_empty() {
        out.push_str(r#"<div class="uml-sec">"#);
        for a in &cls.attributes {
            let vis = if a.visibility.is_empty() {
                "+"
            } else {
                a.visibility.as_str()
            };
            let opt = if a.optional == Some(true) { "?" } else { "" };
            let ty = if a.r#type.is_empty() {
                String::new()
            } else {
                format!(": {}", esc_html(&a.r#type))
            };
            let _ = write!(
                out,
                "<div>{} {}{opt}{ty}</div>",
                esc_html(vis),
                esc_html(&a.name)
            );
        }
        out.push_str("</div>");
    }
    if !cls.operations.is_empty() {
        out.push_str(r#"<div class="uml-sec">"#);
        for op in &cls.operations {
            let vis = if op.visibility.is_empty() {
                "+"
            } else {
                op.visibility.as_str()
            };
            let ret = if op.returns.is_empty() {
                String::new()
            } else {
                format!(": {}", esc_html(&op.returns))
            };
            let _ = write!(
                out,
                "<div>{} {}(){ret}</div>",
                esc_html(vis),
                esc_html(&op.name)
            );
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
}

fn render_annotations(out: &mut String, canvas: &Canvas) {
    let active: Vec<&Annotation> = canvas
        .annotations
        .iter()
        .flatten()
        .filter(|a| a.status != AnnotationStatus::Resolved)
        .collect();
    if active.is_empty() {
        return;
    }
    let by_id: HashMap<&str, &Node> = canvas.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    out.push_str(r#"<svg class="overlay" width="1" height="1">"#);
    for ann in &active {
        let (ox, oy) = annotation_origin(ann, &by_id);
        let color = esc_html(if ann.color.is_empty() {
            "#e05a5a"
        } else {
            ann.color.as_str()
        });
        match ann.kind {
            AnnotationKind::Rect => {
                let x = if ann.w < 0.0 { ox + ann.w } else { ox };
                let y = if ann.h < 0.0 { oy + ann.h } else { oy };
                let _ = write!(
                    out,
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="{color}" stroke-width="2.5" rx="3"/>"#,
                    ann.w.abs(),
                    ann.h.abs()
                );
            }
            AnnotationKind::Arrow => {
                let x2 = ox + ann.dx;
                let y2 = oy + ann.dy;
                let _ = write!(
                    out,
                    r#"<line x1="{ox:.1}" y1="{oy:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{color}" stroke-width="2.5"/>"#
                );
                let _ = write!(
                    out,
                    r#"<circle cx="{x2:.1}" cy="{y2:.1}" r="4.5" fill="{color}"/>"#
                );
            }
            AnnotationKind::Stroke => {
                if ann.points.len() >= 4 {
                    let mut pts = String::new();
                    for &[px, py] in ann.points.as_chunks::<2>().0 {
                        let _ = write!(pts, "{:.1},{:.1} ", ox + px, oy + py);
                    }
                    let _ = write!(
                        out,
                        r#"<polyline points="{pts}" fill="none" stroke="{color}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>"#
                    );
                }
            }
            AnnotationKind::Pin | AnnotationKind::Text => {}
        }
    }
    out.push_str("</svg>");

    let mut pin_num = 0usize;
    for ann in &active {
        let (ox, oy) = annotation_origin(ann, &by_id);
        let color = esc_html(if ann.color.is_empty() {
            "#e05a5a"
        } else {
            ann.color.as_str()
        });
        match ann.kind {
            AnnotationKind::Pin => {
                pin_num += 1;
                let _ = write!(
                    out,
                    r#"<div class="ann-pin" style="left:{ox:.1}px;top:{oy:.1}px;"><div class="ann-dot" style="background:{color};">{pin_num}</div>"#,
                );
                if !ann.text.is_empty() {
                    let _ = write!(
                        out,
                        r#"<div class="ann-bubble">{}</div>"#,
                        esc_html(&ann.text)
                    );
                }
                out.push_str("</div>");
            }
            AnnotationKind::Text => {
                let _ = write!(
                    out,
                    r#"<div class="ann-label" style="left:{ox:.1}px;top:{oy:.1}px;color:{color};border:1px solid {color};">{}</div>"#,
                    esc_html(&ann.text)
                );
            }
            AnnotationKind::Rect if !ann.text.is_empty() => {
                let _ = write!(out, r#"<div class="ann-label" style="left:{ox}px;top:{oy}px;transform:translateY(-100%);white-space:pre;color:{color}">{}</div>"#,esc_html(&ann.text));
            }
            AnnotationKind::Rect | AnnotationKind::Arrow | AnnotationKind::Stroke => {}
        }
    }
}

fn annotation_origin(ann: &Annotation, by_id: &HashMap<&str, &Node>) -> (f64, f64) {
    if let Some(nid) = ann.node_id.as_deref()
        && let Some(node) = by_id.get(nid)
    {
        return (node.x + ann.x, node.y + ann.y);
    }
    (ann.ax, ann.ay)
}

fn estimate_uml_class_height(cls: &UmlClass) -> f64 {
    let lines = cls.values.len() + cls.attributes.len() + cls.operations.len();
    #[allow(clippy::cast_precision_loss)]
    {
        64.0 + (lines as f64) * 18.0
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}
