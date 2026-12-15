//! Annotation reading and resolution MCP tools.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::{ContentBlock, ToolSpec, canvas_prop, merge_props, schema, str_of, text_block, url_encode};
use crate::client::McpClient;

pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    vec![
        ToolSpec {
            name: "get_annotations",
            description: "Read what the user marked up for you on a canvas (Annotate mode → Send to agent): comment pins, text labels, pen strokes, arrows and boxes. Each mark has an id, kind, status, the board it sits on (nodeId) and its position on that board, plus the user's text. status: active (default: open + sent) | open (not sent yet) | sent | resolved | all. Pass batch_id (from the notification) to read one send. With include_image: true you also get a picture of the marked area with the marks drawn on it. When you have acted on them, call resolve_annotations.",
            input_schema: merge_props(&[
                &cp,
                &json!({
                    "batch_id": { "type": "string", "description": "Only the marks of this send (the batch id from the notification)." },
                    "status": { "type": "string", "enum": ["active", "open", "sent", "resolved", "all"] },
                    "include_image": { "type": "boolean", "description": "Also capture a PNG of the marked area with the marks on it (default false)." }
                }),
            ]),
        },
        ToolSpec {
            name: "resolve_annotations",
            description: "Mark annotations as done — they disappear from the user's canvas. Optionally leave a short reply, which the user sees when they click the mark. Call this after you have acted on what the user marked.",
            input_schema: schema(
                json!({
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Annotation ids (from get_annotations)." },
                    "reply": { "type": "string", "description": "Optional short answer shown on the marks, e.g. 'made the button primary'." }
                }),
                &["ids"],
            ),
        },
    ]
}

pub(super) async fn run(
    client: &McpClient,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Vec<ContentBlock>, String>> {
    match name {
        "get_annotations" => Some(get_annotations(client, args, session).await),
        "resolve_annotations" => Some(resolve_annotations(client, args).await),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
async fn get_annotations(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let status = args
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("active");
    let c = client
        .api(
            "GET",
            &format!("/api/canvases/{}", url_encode(&canvas)),
            None,
        )
        .await?;
    let list_val = client
        .api(
            "GET",
            &format!(
                "/api/canvases/{}/annotations?status={}",
                url_encode(&canvas),
                url_encode(status)
            ),
            None,
        )
        .await?;
    let mut list = list_val.as_array().cloned().unwrap_or_default();
    if let Some(batch_id) = args.get("batch_id").and_then(Value::as_str) {
        let batch = c
            .get("annotationBatches")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|b| b.get("id").and_then(Value::as_str) == Some(batch_id))
            })
            .ok_or_else(|| format!("batch \"{batch_id}\" not found on canvas \"{canvas}\""))?;
        let ids: HashSet<&str> = batch
            .get("annotationIds")
            .and_then(Value::as_array)
            .map_or_default(|arr| arr.iter().filter_map(Value::as_str).collect());
        list.retain(|x| {
            x.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| ids.contains(id))
        });
    }
    if list.is_empty() {
        let status_label = if status == "active" {
            "open or sent"
        } else {
            status
        };
        return text_block(format!(
            "No {status_label} annotations on canvas \"{}\" ({canvas}).",
            str_of(&c, "name")
        ));
    }

    let by_id: HashMap<&str, &Value> = c
        .get("nodes")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|n| Some((n.get("id")?.as_str()?, n)))
                .collect()
        });

    let lines: Vec<String> = list
        .iter()
        .map(|x| {
            let nid = x.get("nodeId").and_then(Value::as_str);
            let node = nid.and_then(|id| by_id.get(id).copied());
            let where_str = if let Some(n) = node {
                format!(
                    "on \"{}\" (node {}) at ({}, {}) of the board",
                    str_of(n, "title"),
                    str_of(n, "id"),
                    round_i64(&x["x"]),
                    round_i64(&x["y"])
                )
            } else {
                format!(
                    "on the canvas at ({}, {})",
                    round_i64(&x["ax"]),
                    round_i64(&x["ay"])
                )
            };
            let kind = str_of(x, "kind");
            let what = match kind {
                "pin" | "text" => {
                    format!(
                        "{kind} {}",
                        serde_json::to_string(&x["text"]).unwrap_or_default()
                    )
                }
                "rect" => {
                    let mut desc = format!("box {}x{}", round_i64(&x["w"]), round_i64(&x["h"]));
                    if !str_of(x, "text").is_empty() {
                        desc.push(' ');
                        desc.push_str(&x["text"].to_string());
                    }
                    desc
                }
                "arrow" => format!(
                    "arrow to ({}, {})",
                    round_sum(&x["x"], &x["dx"]),
                    round_sum(&x["y"], &x["dy"])
                ),
                _ => {
                    let pts = x.get("points").and_then(Value::as_array).map_or(0, Vec::len);
                    format!("pen stroke ({} points)", pts / 2)
                }
            };
            let reply = x
                .get("reply")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map_or_else(String::new, |r| {
                    format!(
                        " — your reply: {}",
                        serde_json::to_string(r).unwrap_or_default()
                    )
                });
            format!(
                "- {} [{}] {what} {where_str}{reply}",
                str_of(x, "id"),
                str_of(x, "status")
            )
        })
        .collect();

    let summary = format!(
        "{} annotation(s) on canvas \"{}\" ({canvas}):\n{}",
        list.len(),
        str_of(&c, "name"),
        lines.join("\n")
    );
    if args.get("include_image").and_then(Value::as_bool) != Some(true) {
        return text_block(summary);
    }

    let box_rect = annotation_box(&list, &by_id);
    let shot = client
        .api(
            "POST",
            "/api/screenshot",
            Some(json!({
                "canvasId": canvas,
                "box": { "x": box_rect.0, "y": box_rect.1, "w": box_rect.2, "h": box_rect.3 },
                "width": 1280,
                "height": 800,
                "preferOpenTab": false,
            })),
        )
        .await?;
    #[allow(clippy::cast_possible_truncation)]
    let (bx, by, bw, bh) = (
        box_rect.0.round() as i64,
        box_rect.1.round() as i64,
        box_rect.2.round() as i64,
        box_rect.3.round() as i64,
    );
    Ok(vec![
        ContentBlock::Image {
            data: str_of(&shot, "pngBase64").to_owned(),
            mime_type: "image/png".to_owned(),
        },
        ContentBlock::Text {
            text: format!(
                "{summary}\n\nThe image shows the marked area with the marks on it: canvas box x={bx} y={by} w={bw} h={bh}."
            ),
        },
    ])
}

async fn resolve_annotations(client: &McpClient, args: &Value) -> Result<Vec<ContentBlock>, String> {
    let ids: Vec<&str> = args
        .get("ids")
        .and_then(Value::as_array)
        .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
    if ids.is_empty() {
        return Err("ids is required".to_owned());
    }
    let r = client
        .api(
            "POST",
            "/api/annotations/resolve",
            Some(json!({ "ids": ids, "reply": args.get("reply") })),
        )
        .await?;
    let resolved_len = r["resolved"].as_array().map_or(0, Vec::len);
    let missing = ids.len().saturating_sub(resolved_len);
    let suffix = if missing > 0 {
        format!(" ({missing} not found or already resolved)")
    } else {
        String::new()
    };
    text_block(format!("Resolved {resolved_len} annotation(s){suffix}."))
}

fn annotation_box(list: &[Value], by_id: &HashMap<&str, &Value>) -> (f64, f64, f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut add = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for a in list {
        let node = a
            .get("nodeId")
            .and_then(Value::as_str)
            .and_then(|id| by_id.get(id).copied());
        let ax = a["ax"].as_f64().unwrap_or(0.0);
        let ay = a["ay"].as_f64().unwrap_or(0.0);
        let x = a["x"].as_f64().unwrap_or(0.0);
        let y = a["y"].as_f64().unwrap_or(0.0);
        let (ox, oy) = match node {
            Some(n) => (
                n["x"].as_f64().unwrap_or(0.0) + x,
                n["y"].as_f64().unwrap_or(0.0) + y,
            ),
            None => (ax, ay),
        };
        add(ox, oy);
        match str_of(a, "kind") {
            "rect" => add(
                ox + a["w"].as_f64().unwrap_or(0.0),
                oy + a["h"].as_f64().unwrap_or(0.0),
            ),
            "arrow" => add(
                ox + a["dx"].as_f64().unwrap_or(0.0),
                oy + a["dy"].as_f64().unwrap_or(0.0),
            ),
            "stroke" => {
                if let Some(pts) = a.get("points").and_then(Value::as_array) {
                    let mut i = 0;
                    while i + 1 < pts.len() {
                        add(
                            ox + pts[i].as_f64().unwrap_or(0.0),
                            oy + pts[i + 1].as_f64().unwrap_or(0.0),
                        );
                        i += 2;
                    }
                }
            }
            _ => {}
        }
        if let Some(n) = node {
            let nx = n["x"].as_f64().unwrap_or(0.0);
            let ny = n["y"].as_f64().unwrap_or(0.0);
            let nw = n["w"].as_f64().unwrap_or(0.0);
            let nh = n["h"].as_f64().unwrap_or(0.0);
            add(nx, ny);
            add(nx + nw, ny + nh);
        }
    }
    let pad = 60.0;
    (
        min_x - pad,
        min_y - pad,
        (max_x - min_x + pad * 2.0).max(200.0),
        (max_y - min_y + pad * 2.0).max(150.0),
    )
}

#[allow(clippy::cast_possible_truncation)]
fn round_i64(v: &Value) -> i64 {
    v.as_f64().unwrap_or(0.0).round() as i64
}

#[allow(clippy::cast_possible_truncation)]
fn round_sum(a: &Value, b: &Value) -> i64 {
    (a.as_f64().unwrap_or(0.0) + b.as_f64().unwrap_or(0.0)).round() as i64
}
