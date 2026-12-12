//! Demo canvas seeder binary (`canvas-demo`) for `agent-canvas`.
//!
//! Seeds (or refreshes) the interactive Lua UI demo canvases against a running `canvas-server`.

use std::io::Write as _;

use anyhow::{Context as _, bail};
use clap::{Parser, ValueEnum};
use serde_json::{Value, json};

const PLAN_BUILDER_LUA: &str = include_str!("../../../../scripts/demo-uis/plan-builder.lua");
const APPROVAL_GATE_LUA: &str = include_str!("../../../../scripts/demo-uis/approval-gate.lua");
const STATE_INSPECTOR_LUA: &str = include_str!("../../../../scripts/demo-uis/state-inspector.lua");
const JSON_TOOL_LUA: &str = include_str!("../../../../scripts/demo-uis/json-tool.lua");
const INCIDENT_REPORT_LUA: &str = include_str!("../../../../scripts/demo-uis/incident-report.lua");

const UI_DEMO_NOTE: &str = "\
### Try the loop

1. Change the plan or seats, then hit **Send to agent**.
2. Ask the agent: *“what plan did I just pick?”* → it calls `get_ui_events`.
3. Hit **Approve** on the release gate and ask *“did I approve the deploy?”*
4. Reload the canvas: the counter and inputs are still there (`canvas.state`).
5. Ask the agent to *“push a new counter value into the inspector”* → `set_ui_state` updates the live app.

Every card was created with `create_ui`; their source is plain Lua in `scripts/demo-uis/` and runs in the native viewer.";

const INCIDENT_DEMO_NOTE: &str = "\
## Try the incident demo

1. **Acknowledge → Mitigate → Resolve.** The KPIs recover and the timer stops.
2. Watch the four KPI cards and affected-resources table update as the status changes.
3. Tick a triage item or save a note — the agent can read it.
4. **Hand to agent**, then ask: *“what's the incident status and what did I do?”*
5. The agent can push changes back: *“add an agent note to the incident”* or *“mark it mitigated”*.

Everything persists across reloads (state lives on the card), and every action is an event in `get_ui_events`.";

#[derive(Debug, Clone, Copy, ValueEnum)]
enum DemoSuite {
    /// Seed the "Canvas UI demo" canvas (Plan builder, Approval gate, State inspector, JSON tool).
    Ui,
    /// Seed the "Incident INC-2026-114" canvas.
    Incident,
    /// Seed both demo canvases.
    All,
}

#[derive(Debug, Parser)]
#[command(name = "canvas-demo", about = "Seed interactive Lua UI demo canvases on canvas-server.")]
struct Args {
    /// Which demo suite to seed.
    #[arg(value_enum, default_value_t = DemoSuite::Ui)]
    suite: DemoSuite,

    /// Target `canvas-server` URL (defaults to `http://127.0.0.1:$CANVAS_PORT`).
    #[arg(long, env = "CANVAS_URL")]
    url: Option<String>,

    /// Target `canvas-server` port when `--url` is not set.
    #[arg(long, env = "CANVAS_PORT", default_value_t = 4477)]
    port: u16,

    /// Optional session workspace to seed canvases into.
    #[arg(long, env = "OPENCODE_SESSION_ID")]
    session: Option<String>,
}

struct SeedItem<'a> {
    title: &'a str,
    kind: &'a str,
    author: &'a str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    content: &'a str,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let base = args
        .url
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", args.port));
    let base = base.trim_end_matches('/');
    let session = args
        .session
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let http = reqwest::Client::new();

    match args.suite {
        DemoSuite::Ui => seed_ui_demo(&http, base, session).await?,
        DemoSuite::Incident => seed_incident_demo(&http, base, session).await?,
        DemoSuite::All => {
            seed_ui_demo(&http, base, session).await?;
            seed_incident_demo(&http, base, session).await?;
        }
    }

    Ok(())
}

async fn seed_ui_demo(
    http: &reqwest::Client,
    base: &str,
    session: Option<&str>,
) -> anyhow::Result<()> {
    let items = [
        SeedItem {
            title: "Plan builder",
            kind: "ui",
            author: "agent",
            x: 0.0,
            y: 0.0,
            w: 520.0,
            h: 660.0,
            content: PLAN_BUILDER_LUA,
        },
        SeedItem {
            title: "Approval gate",
            kind: "ui",
            author: "agent",
            x: 600.0,
            y: 0.0,
            w: 440.0,
            h: 340.0,
            content: APPROVAL_GATE_LUA,
        },
        SeedItem {
            title: "State inspector",
            kind: "ui",
            author: "agent",
            x: 600.0,
            y: 440.0,
            w: 440.0,
            h: 400.0,
            content: STATE_INSPECTOR_LUA,
        },
        SeedItem {
            title: "JSON tool",
            kind: "ui",
            author: "agent",
            x: 0.0,
            y: 800.0,
            w: 560.0,
            h: 540.0,
            content: JSON_TOOL_LUA,
        },
        SeedItem {
            title: "Try the loop",
            kind: "note",
            author: "user",
            x: 1100.0,
            y: 0.0,
            w: 400.0,
            h: 380.0,
            content: UI_DEMO_NOTE,
        },
    ];
    seed_canvas(http, base, session, "Canvas UI demo", &items).await
}

async fn seed_incident_demo(
    http: &reqwest::Client,
    base: &str,
    session: Option<&str>,
) -> anyhow::Result<()> {
    let items = [
        SeedItem {
            title: "Incident INC-2026-114",
            kind: "ui",
            author: "agent",
            x: 0.0,
            y: 0.0,
            w: 680.0,
            h: 900.0,
            content: INCIDENT_REPORT_LUA,
        },
        SeedItem {
            title: "Try the incident demo",
            kind: "note",
            author: "agent",
            x: 720.0,
            y: 0.0,
            w: 400.0,
            h: 330.0,
            content: INCIDENT_DEMO_NOTE,
        },
    ];
    seed_canvas(http, base, session, "Incident INC-2026-114", &items).await
}

async fn seed_canvas(
    http: &reqwest::Client,
    base: &str,
    session: Option<&str>,
    name: &str,
    items: &[SeedItem<'_>],
) -> anyhow::Result<()> {
    let mut out = std::io::stdout();
    let list_path = match session {
        Some(s) => format!("/api/canvases?session={}", url_encode(s)),
        None => "/api/canvases".to_owned(),
    };
    let canvases = api(http, base, reqwest::Method::GET, &list_path, None).await?;
    let existing = canvases
        .as_array()
        .and_then(|arr| arr.iter().find(|c| c["name"].as_str() == Some(name)));

    let canvas_id = if let Some(c) = existing {
        let cid = c["id"]
            .as_str()
            .context("canvas missing id")?
            .to_owned();
        if c["mode"].as_str() != Some("ui") {
            let _ = api(
                http,
                base,
                reqwest::Method::PATCH,
                &format!("/api/canvases/{}", url_encode(&cid)),
                Some(json!({ "mode": "ui" })),
            )
            .await?;
        }
        writeln!(out, "using canvas \"{name}\" ({cid})")?;
        cid
    } else {
        let mut body = json!({ "name": name, "mode": "ui" });
        if let Some(s) = session
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("session".to_owned(), Value::String(s.to_owned()));
        }
        let created = api(http, base, reqwest::Method::POST, "/api/canvases", Some(body)).await?;
        let cid = created["id"]
            .as_str()
            .context("created canvas missing id")?
            .to_owned();
        writeln!(out, "created canvas \"{name}\" ({cid})")?;
        cid
    };

    let full = api(
        http,
        base,
        reqwest::Method::GET,
        &format!("/api/canvases/{}", url_encode(&canvas_id)),
        None,
    )
    .await?;
    let existing_nodes = full["nodes"].as_array().map_or(&[][..], Vec::as_slice);

    for item in items {
        let found = existing_nodes.iter().find(|n| {
            n["title"].as_str() == Some(item.title) && n["type"].as_str() == Some(item.kind)
        });
        if let Some(node) = found {
            let nid = node["id"].as_str().context("node missing id")?;
            let _ = api(
                http,
                base,
                reqwest::Method::PATCH,
                &format!("/api/nodes/{}", url_encode(nid)),
                Some(json!({
                    "title": item.title,
                    "x": item.x,
                    "y": item.y,
                    "w": item.w,
                    "h": item.h,
                    "content": item.content,
                })),
            )
            .await?;
            writeln!(out, "  updated {} ({nid})", item.title)?;
        } else {
            let created = api(
                http,
                base,
                reqwest::Method::POST,
                &format!("/api/canvases/{}/nodes", url_encode(&canvas_id)),
                Some(json!({
                    "type": item.kind,
                    "title": item.title,
                    "author": item.author,
                    "x": item.x,
                    "y": item.y,
                    "w": item.w,
                    "h": item.h,
                    "content": item.content,
                })),
            )
            .await?;
            let nid = created["id"].as_str().unwrap_or("");
            writeln!(out, "  created {} ({nid})", item.title)?;
        }
    }

    writeln!(out, "Open with: canvas-ui --url {base} --canvas {canvas_id}\n")?;
    Ok(())
}

async fn api(
    http: &reqwest::Client,
    base: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> anyhow::Result<Value> {
    let url = format!("{base}{path}");
    let mut req = http.request(method.clone(), &url);
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    let resp = req
        .send()
        .await
        .with_context(|| format!("{method} {url} failed (is canvas-server running?)"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let msg = parsed["error"]
            .as_str()
            .unwrap_or(status.canonical_reason().unwrap_or("request failed"));
        bail!("{method} {path} -> {status}: {msg}");
    }
    Ok(parsed)
}

fn url_encode(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
