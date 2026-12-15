//! Bundle and portable folder MCP tools.

use std::fmt::Write as _;

use serde_json::{Value, json};

use super::{
    ContentBlock, ToolSpec, canvas_prop, req_str, schema, schema_from_merged, str_of, text_block,
};
use crate::client::McpClient;

pub(super) fn specs() -> Vec<ToolSpec> {
    let cp = canvas_prop();
    vec![
        ToolSpec {
            name: "save_canvases_to_folder",
            description: "Save canvases to a folder as portable .canvas.json files. Omit canvas_ids to save every canvas of this session's workspace. Include any linked or drill-down canvases you want to keep connected after import; references to canvases not present in the folder are dropped on import. Relative paths resolve against the project root; ~ is expanded.",
            input_schema: schema(
                json!({
                    "folder": { "type": "string", "description": "Destination folder, e.g. ~/canvas-backups/q4 or /tmp/design-snapshot. Created if missing." },
                    "canvas_ids": { "type": "array", "items": { "type": "string" }, "description": "Canvas ids to save. Omit to save every canvas of the workspace." }
                }),
                &["folder"],
            ),
        },
        ToolSpec {
            name: "load_canvases_from_folder",
            description: "Import every .canvas.json file from a folder as new canvases. Canvas, node and edge ids are remapped, so this never overwrites existing canvases. Internal links, parent canvases, drill-down sub-canvases, edges and flows are preserved when all referenced canvases are in the folder. Imported canvases land in this session's workspace.",
            input_schema: schema(
                json!({
                    "folder": { "type": "string", "description": "Folder containing .canvas.json files. Relative paths resolve against the project root; ~ is expanded." },
                    "name_prefix": { "type": "string", "description": "Optional prefix added to imported canvas names." }
                }),
                &["folder"],
            ),
        },
        ToolSpec {
            name: "export_bundle",
            description: "Save a canvas with drill-downs, children and optionally linked canvases. Default: portable .acanvas archive including shared UI state for import_bundle. Use format=html for one offline interactive WebAssembly viewer with board snapshots, diagrams, UML and live Lua UI workspaces. Offline apps save state locally and cannot contact the agent. Relative paths resolve against the project root; ~ is expanded; extension added if missing.",
            input_schema: schema_from_merged(
                &[&cp, &json!({
                    "file": { "type": "string", "description": "Where to write it, e.g. ~/Desktop/pricing-tool.acanvas." },
                    "format": { "type": "string", "enum": ["acanvas", "html"] },
                    "include_links": { "type": "boolean", "description": "Also take related (linked) canvases and what belongs with them (default true)." }
                })],
                &["file"],
            ),
        },
        ToolSpec {
            name: "import_bundle",
            description: "Open an .acanvas file: its canvases are added to this session's workspace as new canvases (fresh ids, so nothing is overwritten), with the links, drill-downs and shared UI state between them kept.",
            input_schema: schema(
                json!({
                    "file": { "type": "string", "description": "Path of the .acanvas file. Relative paths resolve against the project root; ~ is expanded." },
                    "name_prefix": { "type": "string", "description": "Optional prefix added to imported canvas names." }
                }),
                &["file"],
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
        "save_canvases_to_folder" => Some(save_folder(client, args, session).await),
        "load_canvases_from_folder" => Some(load_folder(client, args, session).await),
        "export_bundle" => Some(export_bundle(client, args, session).await),
        "import_bundle" => Some(import_bundle(client, args, session).await),
        _ => None,
    }
}

async fn save_folder(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let folder = req_str(args, "folder")?;
    let r = client
        .api(
            "POST",
            "/api/folders/save",
            Some(json!({
                "folder": folder,
                "canvasIds": args.get("canvas_ids"),
                "session": session.unwrap_or(""),
            })),
        )
        .await?;
    let saved = r["saved"].as_array().cloned().unwrap_or_default();
    if saved.is_empty() {
        return text_block(format!("No canvases saved to {}.", str_of(&r, "folder")));
    }
    let lines: Vec<String> = saved
        .iter()
        .map(|s| {
            format!(
                "- {} (\"{}\") → {}",
                str_of(s, "id"),
                str_of(s, "name"),
                str_of(s, "file")
            )
        })
        .collect();
    text_block(format!(
        "Saved {} canvas(es) to {}:\n{}",
        saved.len(),
        str_of(&r, "folder"),
        lines.join("\n")
    ))
}

async fn load_folder(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let folder = req_str(args, "folder")?;
    let r = client
        .api(
            "POST",
            "/api/folders/load",
            Some(json!({
                "folder": folder,
                "namePrefix": args.get("name_prefix"),
                "session": session,
            })),
        )
        .await?;
    let imported = r["imported"].as_array().cloned().unwrap_or_default();
    let lines: Vec<String> = imported
        .iter()
        .map(|c| {
            let id = str_of(c, "id");
            format!(
                "- \"{}\" id={id} (was {}) → {}",
                str_of(c, "name"),
                str_of(c, "originalId"),
                client.view_url(Some(id), None, session)
            )
        })
        .collect();
    let mut out = format!(
        "Imported {} canvas(es) from {}:\n{}",
        imported.len(),
        str_of(&r, "folder"),
        lines.join("\n")
    );
    if let Some(errs) = r["errors"].as_array()
        && !errs.is_empty()
    {
        let err_lines: Vec<String> = errs
            .iter()
            .map(|e| format!("- {}: {}", str_of(e, "file"), str_of(e, "error")))
            .collect();
        let _ = write!(
            out,
            "\nSkipped {} file(s):\n{}",
            errs.len(),
            err_lines.join("\n")
        );
    }
    text_block(out)
}

async fn export_bundle(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let canvas = client.resolve_canvas(args, session).await?;
    let file = req_str(args, "file")?;
    let links = args.get("include_links").and_then(Value::as_bool) != Some(false);
    let r = client
        .api(
            "POST",
            "/api/bundles/save",
            Some(json!({ "canvas": canvas, "file": file, "links": links, "format": args.get("format") })),
        )
        .await?;
    let bytes = r["bytes"].as_u64().unwrap_or(0);
    let kb = (bytes / 1024).max(1);
    let root = str_of(&r, "root");
    let canvases = r["canvases"].as_array().cloned().unwrap_or_default();
    let summary_lines: Vec<String> = canvases
        .iter()
        .map(|c| {
            let id = str_of(c, "id");
            let suffix = if id == root { " — root" } else { "" };
            format!(
                "- {id} (\"{}\", mode={}){suffix}",
                str_of(c, "name"),
                str_of(c, "mode")
            )
        })
        .collect();
    text_block(format!(
        "Wrote {} ({kb} KB) with {} canvas(es):\n{}",
        str_of(&r, "file"),
        canvases.len(),
        summary_lines.join("\n")
    ))
}

async fn import_bundle(
    client: &McpClient,
    args: &Value,
    session: Option<&str>,
) -> Result<Vec<ContentBlock>, String> {
    let file = req_str(args, "file")?;
    let r = client
        .api(
            "POST",
            "/api/bundles/load",
            Some(json!({
                "file": file,
                "namePrefix": args.get("name_prefix"),
                "session": session,
            })),
        )
        .await?;
    let root = str_of(&r, "root");
    let imported = r["imported"].as_array().cloned().unwrap_or_default();
    let lines: Vec<String> = imported
        .iter()
        .map(|c| {
            let id = str_of(c, "id");
            let suffix = if id == root { " — root" } else { "" };
            format!(
                "- \"{}\" id={id} (was {}){suffix}",
                str_of(c, "name"),
                str_of(c, "originalId")
            )
        })
        .collect();
    text_block(format!(
        "Opened {}: {} canvas(es).\n{}\nView: {}",
        str_of(&r, "file"),
        imported.len(),
        lines.join("\n"),
        client.view_url(Some(root), None, session)
    ))
}
