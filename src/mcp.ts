// Minimal stdio MCP server (JSON-RPC 2.0, newline-delimited) that lets an agent draw on the canvas.
// It talks to the canvas HTTP server and starts it in the background if it isn't running.
import { spawn } from "node:child_process";
import { mkdirSync, openSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { captureScreenshot } from "./screenshot";

const PORT = Number(process.env.CANVAS_PORT ?? 4477);
const BASE = process.env.CANVAS_URL ?? `http://localhost:${PORT}`;
const ROOT = join(import.meta.dir, "..");

const log = (...a: unknown[]) => console.error("[canvas-mcp]", ...a); // stdout is reserved for protocol

// ---- canvas server lifecycle -------------------------------------------------
async function isUp() {
  try { return (await fetch(`${BASE}/api/canvases`, { signal: AbortSignal.timeout(800) })).ok; } catch { return false; }
}
let starting: Promise<void> | null = null;
function ensureServer(): Promise<void> {
  return (starting ??= (async () => {
    if (await isUp()) return;
    if (process.env.CANVAS_URL) throw new Error(`canvas server not reachable at ${BASE}`);
    mkdirSync(join(ROOT, "data"), { recursive: true });
    const out = openSync(join(ROOT, "data", "server.log"), "a");
    const child = spawn(process.execPath, [join(import.meta.dir, "server.ts")], {
      detached: true, stdio: ["ignore", out, out], env: process.env, cwd: ROOT,
    });
    child.unref();
    for (let i = 0; i < 60; i++) {
      await Bun.sleep(100);
      if (await isUp()) { log(`started canvas server at ${BASE}`); return; }
    }
    throw new Error(`could not start canvas server (see ${join(ROOT, "data", "server.log")})`);
  })().catch((e) => { starting = null; throw e; }));
}

/** The server stopped since it was last seen up: forget that, so the next call starts it again. */
function serverGone() {
  starting = null;
}

async function request(method: string, path: string, payload?: unknown) {
  return fetch(BASE + path, {
    method,
    headers: payload ? { "content-type": "application/json" } : {},
    body: payload ? JSON.stringify(payload) : undefined,
  });
}

async function api(method: string, path: string, payload?: unknown) {
  await ensureServer();
  let res: Response;
  try {
    res = await request(method, path, payload);
  } catch {
    // Connection refused: the server died (or was stopped) after it was started. Start it again once.
    serverGone();
    await ensureServer();
    res = await request(method, path, payload);
  }
  const data: any = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error ?? `${res.status} ${res.statusText}`);
  return data;
}

const viewUrl = (canvas?: string, node?: string, session?: string) =>
  `${BASE}/?${session ? `session=${encodeURIComponent(session)}&` : ""}${canvas ? `canvas=${encodeURIComponent(canvas)}` : ""}${node ? `#node=${node}` : ""}`;

// ---- tools -----------------------------------------------------------------
type Args = Record<string, any>;
type ContentBlock =
  | { type: "text"; text: string }
  | { type: "image"; data: string; mimeType: string };
interface Tool {
  name: string;
  description: string;
  inputSchema: object;
  run: (a: Args) => Promise<string | ContentBlock[]>;
}

const geom = {
  x: { type: "number", description: "Left position in canvas px. Omit to auto-place next to the previous item." },
  y: { type: "number", description: "Top position in canvas px. Omit to auto-place." },
  width: { type: "number" },
  height: { type: "number" },
};
const canvasProp = {
  canvas: { type: "string", description: 'Canvas id (default: the "main" canvas of the session). Use list_canvases to see ids.' },
  session: { type: "string", description: "Workspace to act in (default: the calling agent session). The user opens it with ?session=<id>." },
};

/** Keep get_canvas readable when a UI carries a lot of state. */
function previewState(state: unknown) {
  const json = JSON.stringify(state);
  return json.length > 500 ? `${json.slice(0, 500)}… (${json.length} chars)` : state;
}

async function create(type: string, a: Args, content: string, title: string, extra?: Record<string, unknown>) {
  const canvas = await resolveCanvas(a);
  const n = await api("POST", `/api/canvases/${encodeURIComponent(canvas)}/nodes`, {
    type, title, content, x: a.x, y: a.y, w: a.width, h: a.height, author: "agent", ...extra,
  });
  return `Created ${type} "${n.title}" id=${n.id} on canvas "${canvas}" at (${n.x}, ${n.y}) size ${n.w}x${n.h}.\nView: ${viewUrl(canvas, n.id, sessionOf(a))}`;
}

const tools: Tool[] = [
  {
    name: "list_canvases",
    description: "List all canvases (separate boards/pages), with mode, node counts and related-canvas links.",
    description: "List the canvases of this session's workspace (or of every session with all_sessions: true), with mode, node counts and related-canvas links.",
    inputSchema: { type: "object", properties: { ...canvasProp, all_sessions: { type: "boolean", description: "List the canvases of every session, not just this one." } } },
    run: async (a) => {
      const session = sessionOf(a);
      const list = await api("GET", `/api/canvases?session=${encodeURIComponent(a.all_sessions ? "*" : session ?? "")}`);
      const where = a.all_sessions ? "any session" : session ? `session "${session}"` : "the default workspace";
      if (!list.length) return `No canvases in ${where} yet. Creating anything targets ${session ? "this session's main canvas" : '"main"'}. UI: ${viewUrl(undefined, undefined, session)}`;
      return list.map((c: any) => {
        const related = Array.isArray(c.links) && c.links.length ? `, related: ${c.links.join(", ")}` : "";
        const sess = a.all_sessions ? `, session=${c.session ?? "(default)"}` : "";
        return `- ${c.id} ("${c.name}", mode=${c.mode ?? "board"}) — ${c.nodes} items, updated ${c.updatedAt}${sess}${related}`;
      }).join("\n") + `\nSession: ${session ?? "(default workspace)"}\nUI: ${viewUrl(undefined, undefined, session)}`;
    },
  },
  {
    name: "create_canvas",
    description: 'Create a new canvas, e.g. one per project or topic. Set mode="ui" for a non-infinite workspace with dockable boards (best for interactive apps), mode="diagram" for interactive click-through node graphs, mode="uml" for a UML model (class diagrams, state machines, sequences) that can generate code, or "board" (default) for infinite mockups/notes. Set parent_canvas_id when creating a drill-down subgraph canvas. The canvas is created in the session\'s workspace unless `session` says otherwise.',
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string" },
        mode: { type: "string", enum: ["board", "diagram", "ui", "uml"], description: 'Canvas interaction mode ("board", "diagram", "ui" or "uml")' },
        parent_canvas_id: { type: "string", description: "Optional parent canvas id for breadcrumb navigation when drilling into a subgraph." },
        session: canvasProp.session,
      },
      required: ["name"],
    },
    run: async (a) => {
      const session = sessionOf(a);
      const c = await api("POST", "/api/canvases", { name: a.name, mode: a.mode, parentCanvasId: a.parent_canvas_id, session });
      return `Created canvas id="${c.id}" mode="${c.mode ?? "board"}"${c.session ? ` in session "${c.session}"` : ""}. View: ${viewUrl(c.id, undefined, c.session)}`;
    },
  },
  {
    name: "set_canvas_mode",
    description:
      'Switch a canvas between "board", "diagram", "ui" (non-infinite dockable workspace) and "uml" (UML model), and optionally define guided walkthrough `flows` (sequences of node_ids with captions that users can step through in Diagram mode).',
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        mode: { type: "string", enum: ["board", "diagram", "ui", "uml"] },
        flows: {
          type: "array",
          description: "Optional interactive walkthrough flows across nodes in Diagram mode.",
          items: {
            type: "object",
            properties: {
              name: { type: "string" },
              steps: {
                type: "array",
                items: {
                  type: "object",
                  properties: {
                    node_id: { type: "string" },
                    caption: { type: "string" },
                    edges: { type: "array", items: { type: "string" } },
                  },
                  required: ["node_id", "caption"],
                },
              },
            },
            required: ["name", "steps"],
          },
        },
      },
    },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const flows = Array.isArray(a.flows)
        ? a.flows.map((f: any) => ({
            name: f.name,
            steps: (f.steps ?? []).map((s: any) => ({
              nodeId: s.node_id ?? s.nodeId,
              caption: s.caption ?? "",
              ...(Array.isArray(s.edges) ? { edges: s.edges } : {}),
            })),
          }))
        : undefined;
      const c = await api("PATCH", `/api/canvases/${encodeURIComponent(canvas)}`, { mode: a.mode, flows });
      return `Updated canvas "${c.id}" (mode=${c.mode ?? "board"}, flows=${c.flows?.length ?? 0}). View: ${viewUrl(c.id, undefined, c.session)}`;
    },
  },
  {
    name: "get_canvas",
    description:
      "Read a canvas: mode, flows, every item's id, type, title, author, position/size and a short content preview, plus arrows. " +
      'Items with author "user" were added by the human — treat their notes as feedback/requests. ' +
      "viewer.focusedNodeId is the board the user currently has in focus (what they are looking at), or null. " +
      "Use get_node for full content.",
    inputSchema: { type: "object", properties: { ...canvasProp } },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const c = await api("GET", `/api/canvases/${encodeURIComponent(canvas)}`);
      const nodes = c.nodes.map((n: any) => ({
        id: n.id, type: n.type, title: n.title,
        ...(n.group ? { group: n.group } : {}),
        ...(n.subtitle ? { subtitle: n.subtitle } : {}),
        ...(n.meta ? { meta: n.meta } : {}),
        ...(n.parentId ? { parentId: n.parentId } : {}),
        ...(n.collapsed ? { collapsed: true } : {}),
        ...(n.subCanvasId ? { subCanvasId: n.subCanvasId } : {}),
        author: n.author,
        ...(n.state !== undefined ? { state: previewState(n.state) } : {}),
        x: n.x, y: n.y, w: n.w, h: n.h, versions: n.history.length + 1,
        preview: n.content.length > 240 ? n.content.slice(0, 240) + "…" : n.content,
      }));
      return JSON.stringify({
        id: c.id, name: c.name, mode: c.mode ?? "board", session: c.session ?? null,
        ...(c.parentCanvasId ? { parentCanvasId: c.parentCanvasId } : {}),
        flows: c.flows ?? [], links: c.links ?? [],
        ...(c.shared && Object.keys(c.shared).length ? { shared: previewState(c.shared) } : {}),
        viewer: c.viewer ?? null, url: viewUrl(c.id, undefined, c.session), nodes, edges: c.edges,
      }, null, 2);
    },
  },
  {
    name: "link_canvases",
    description:
      "Link two canvases as related. Links are symmetric and idempotent; related canvases appear in a dock in the UI " +
      "and can be opened from there. Use this to keep satellite canvases discoverable without forcing a parent/child hierarchy.",
    inputSchema: {
      type: "object",
      properties: {
        canvas: { type: "string", description: 'First canvas id (default "main").' },
        linked_canvas: { type: "string", description: "The other canvas id to relate it to." },
      },
      required: ["linked_canvas"],
    },
    run: async (a) => {
      const cid = await resolveCanvas(a);
      const r = await api("POST", `/api/canvases/${encodeURIComponent(cid)}/links`, { to: a.linked_canvas });
      return `Linked "${r.canvas.name}" (${r.canvas.id}) ↔ "${r.linked.name}" (${r.linked.id}).`;
    },
  },
  {
    name: "unlink_canvases",
    description: "Remove a related-canvas link (symmetric, like link_canvases).",
    inputSchema: {
      type: "object",
      properties: {
        canvas: { type: "string", description: 'First canvas id (default "main").' },
        linked_canvas: { type: "string", description: "The other canvas id to unlink." },
      },
      required: ["linked_canvas"],
    },
    run: async (a) => {
      const cid = await resolveCanvas(a);
      const r = await api("DELETE", `/api/canvases/${encodeURIComponent(cid)}/links/${encodeURIComponent(a.linked_canvas)}`);
      return `Unlinked "${r.canvas.name}" (${r.canvas.id}) ↔ "${r.linked.name}" (${r.linked.id}).`;
    },
  },
  {
    name: "save_canvases_to_folder",
    description:
      "Save canvases to a folder as portable .canvas.json files. Omit canvas_ids to save every canvas of this session's workspace. " +
      "Include any linked or drill-down canvases you want to keep connected after import; references to canvases " +
      "not present in the folder are dropped on import. Relative paths resolve against the project root; ~ is expanded.",
    inputSchema: {
      type: "object",
      properties: {
        folder: { type: "string", description: "Destination folder, e.g. ~/canvas-backups/q4 or /tmp/design-snapshot. Created if missing." },
        canvas_ids: { type: "array", items: { type: "string" }, description: "Canvas ids to save. Omit to save every canvas of the workspace." },
      },
      required: ["folder"],
    },
    run: async (a) => {
      const r = await api("POST", "/api/folders/save", { folder: a.folder, canvasIds: a.canvas_ids, session: sessionOf(a) ?? "" });
      if (!r.saved.length) return `No canvases saved to ${r.folder}.`;
      return `Saved ${r.saved.length} canvas(es) to ${r.folder}:\n` +
        r.saved.map((s: any) => `- ${s.id} ("${s.name}") → ${s.file}`).join("\n");
    },
  },
  {
    name: "load_canvases_from_folder",
    description:
      "Import every .canvas.json file from a folder as new canvases. Canvas, node and edge ids are remapped, so this " +
      "never overwrites existing canvases. Internal links, parent canvases, drill-down sub-canvases, edges and flows " +
      "are preserved when all referenced canvases are in the folder. Imported canvases land in this session's workspace.",
    inputSchema: {
      type: "object",
      properties: {
        folder: { type: "string", description: "Folder containing .canvas.json files. Relative paths resolve against the project root; ~ is expanded." },
        name_prefix: { type: "string", description: "Optional prefix added to imported canvas names." },
      },
      required: ["folder"],
    },
    run: async (a) => {
      const session = sessionOf(a);
      const r = await api("POST", "/api/folders/load", { folder: a.folder, namePrefix: a.name_prefix, session });
      let out = `Imported ${r.imported.length} canvas(es) from ${r.folder}:\n` +
        r.imported.map((c: any) => `- "${c.name}" id=${c.id} (was ${c.originalId}) → ${viewUrl(c.id, undefined, session)}`).join("\n");
      if (r.errors?.length) {
        out += `\nSkipped ${r.errors.length} file(s):\n` + r.errors.map((e: any) => `- ${e.file}: ${e.error}`).join("\n");
      }
      return out;
    },
  },
  {
    name: "export_bundle",
    description:
      "Save a canvas, and every canvas that belongs with it, as one .acanvas file: its drill-down (sub_canvas_id) and " +
      "child canvases, and by default its related (linked) canvases, with boards, arrows, layout, flows, UML, open " +
      "annotations and the shared UI state. The user can open it with the ⤒ button in the canvas UI, or you with " +
      "import_bundle. Relative paths resolve against the project root; ~ is expanded; .acanvas is added if missing.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        file: { type: "string", description: "Where to write it, e.g. ~/Desktop/pricing-tool.acanvas." },
        include_links: { type: "boolean", description: "Also take related (linked) canvases and what belongs with them (default true)." },
      },
      required: ["file"],
    },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const r = await api("POST", "/api/bundles/save", { canvas, file: a.file, links: a.include_links !== false });
      return `Wrote ${r.file} (${Math.max(1, Math.round(r.bytes / 1024))} KB) with ${r.canvases.length} canvas(es):\n` +
        r.canvases.map((c: any) => `- ${c.id} ("${c.name}", mode=${c.mode})${c.id === r.root ? " — root" : ""}`).join("\n");
    },
  },
  {
    name: "import_bundle",
    description:
      "Open an .acanvas file: its canvases are added to this session's workspace as new canvases (fresh ids, so nothing " +
      "is overwritten), with the links, drill-downs and shared UI state between them kept.",
    inputSchema: {
      type: "object",
      properties: {
        file: { type: "string", description: "Path of the .acanvas file. Relative paths resolve against the project root; ~ is expanded." },
        name_prefix: { type: "string", description: "Optional prefix added to imported canvas names." },
      },
      required: ["file"],
    },
    run: async (a) => {
      const session = sessionOf(a);
      const r = await api("POST", "/api/bundles/load", { file: a.file, namePrefix: a.name_prefix, session });
      return `Opened ${r.file}: ${r.imported.length} canvas(es).\n` +
        r.imported.map((c: any) => `- "${c.name}" id=${c.id} (was ${c.originalId})${c.id === r.root ? " — root" : ""}`).join("\n") +
        `\nView: ${viewUrl(r.root, undefined, session)}`;
    },
  },
  {
    name: "create_html_board",
    description:
      "Draw a UI mockup as a board: a complete HTML document rendered live in a sandboxed iframe (scripts allowed). " +
      'CDN scripts work, e.g. <script src="https://cdn.tailwindcss.com"></script>. Size the board to the viewport you design ' +
      "for (default 960x640; e.g. 390x844 for mobile, 1280x800 for desktop). Include all CSS/JS inline.",
    inputSchema: {
      type: "object",
      properties: { title: { type: "string" }, html: { type: "string" }, ...canvasProp, ...geom },
      required: ["title", "html"],
    },
    run: (a) => create("html", a, a.html, a.title),
  },
  {
    name: "create_ui",
    description:
      "Create an INTERACTIVE app card: real HTML+JS that runs live on the canvas and can talk back to the agent. " +
      "Inside the app, use the injected `window.canvas` API:\n" +
      "  canvas.state.get() / canvas.state.set(v) / canvas.state.update(patch) — persistent JSON, survives reloads and content edits\n" +
      "  canvas.emit(type, payload) — record a user action the agent can read later with get_ui_events\n" +
      "  canvas.on('state', fn) — react when the agent pushes new state (via set_ui_state)\n" +
      "  canvas.shared.get(key) / .all() / .set(key, value) / .set({k: v}) / .update(key, fn) / .delete(key) — JSON shared by EVERY board " +
      "on this canvas; canvas.shared.on(key | '*', (value, {key, origin}) => …) fires when any board (or the agent, via set_shared_state) " +
      "changes it. Use it to make boards work together (a filter board drives a chart board). Namespace keys by feature, e.g. " +
      "'filters.region', 'selection.ids'; keep per-board UI details in canvas.state.\n" +
      "  canvas.notify(text), canvas.setTitle(text), canvas.resize({height, width}), canvas.open(nodeIdOrCanvasId), canvas.focus(nodeId)\n" +
      "  canvas.theme — the canvas palette (bg/fg/border/accent/ok/warn/err…); canvas.node {id, title}\n" +
      "Scripts run in a sandboxed iframe: no cookies/localStorage, so persist with canvas.state. Useful for settings panels, " +
      "calculators, filters, JSON/regex tools, decision/approval gates and dashboards whose 'submit' emits an event. " +
      "For a plain non-interactive mockup use create_html_board instead.",
    inputSchema: {
      type: "object",
      properties: {
        title: { type: "string" },
        html: { type: "string", description: "Complete HTML document. Add <meta name=color-scheme content=dark> and style it with canvas.theme or your own CSS." },
        state: { type: "object", description: "Optional initial JSON state." },
        ...canvasProp,
        ...geom,
      },
      required: ["title", "html"],
    },
    run: (a) => create(
      "html",
      { ...a, width: a.width ?? 520, height: a.height ?? 660 },
      a.html,
      a.title,
      a.state !== undefined ? { state: a.state } : undefined,
    ),
  },
  {
    name: "create_diagram",
    description:
      "Draw a diagram from Mermaid source (flowchart, sequenceDiagram, classDiagram, erDiagram, stateDiagram-v2, C4Context, " +
      "architecture-beta, gantt, mindmap, …). Good for architecture, data flow, and component relationships. Do not wrap in ``` fences.",
    inputSchema: {
      type: "object",
      properties: { title: { type: "string" }, mermaid: { type: "string" }, ...canvasProp, ...geom },
      required: ["title", "mermaid"],
    },
    run: (a) => create("diagram", a, a.mermaid.replace(/^```(?:mermaid)?\s*|\s*```\s*$/g, ""), a.title),
  },
  {
    name: "create_card",
    description:
      "Create a compact interactive diagram node card (best used on a mode='diagram' canvas with `connect` arrows between cards). " +
      "Clicking the card on the canvas spotlights its connected edges/neighbors and opens `details` (Markdown + code snippets) in the Inspector Drawer.",
    inputSchema: {
      type: "object",
      properties: {
        title: { type: "string", description: "Node title, e.g. file path or service name" },
        subtitle: { type: "string", description: "Short 1-line role shown on the card" },
        group: { type: "string", description: 'Layer/category pill, e.g. "MCP", "Server", "UI", "Storage"' },
        color: { type: "string", description: 'Hex accent color, e.g. "#60a5fa", "#a78bfa", "#34d399", "#fb7185", "#fbbf24"' },
        meta: { type: "string", description: 'Compact monospace metadata, e.g. "163 LOC" or "Port 4477"' },
        details: { type: "string", description: "Full Markdown explanation, symbols, and code snippets shown in the Inspector Drawer" },
        parent_id: { type: "string", description: "Optional parent group node id to place this card inside a subgraph container." },
        sub_canvas_id: { type: "string", description: "Optional drill-down child canvas id (adds a Dive-In button to open the deeper subgraph)." },
        ...canvasProp,
        ...geom,
      },
      required: ["title"],
    },
    run: (a) => create("card", a, a.details ?? "", a.title, {
      subtitle: a.subtitle, group: a.group, color: a.color, meta: a.meta,
      parentId: a.parent_id, subCanvasId: a.sub_canvas_id,
    }),
  },
  {
    name: "create_group",
    description:
      "Create a collapsible subgraph container on the canvas (best in mode='diagram'). Pass `children` (array of node ids) to group them and auto-fit padded bounds around them! " +
      "Dragging the group moves its children together; collapsing hides children and reroutes external arrows to the group. Optionally set `sub_canvas_id` for drill-down into a dedicated subgraph canvas.",
    inputSchema: {
      type: "object",
      properties: {
        title: { type: "string", description: "Subgraph title, e.g. 'Backend Server & Storage'" },
        subtitle: { type: "string", description: "Short summary shown in header / collapsed state" },
        color: { type: "string", description: 'Hex accent color, e.g. "#60a5fa", "#a78bfa", "#34d399", "#fb7185"' },
        meta: { type: "string", description: "Optional compact metadata tag" },
        details: { type: "string", description: "Markdown description shown in Inspector Drawer when clicked" },
        children: { type: "array", items: { type: "string" }, description: "Node ids to assign into this subgraph (also auto-sizes the container if x/y/width/height omitted)" },
        parent_id: { type: "string", description: "Optional outer group node id for nested subgraphs" },
        collapsed: { type: "boolean", description: "Start collapsed into a compact summary node" },
        sub_canvas_id: { type: "string", description: "Optional drill-down canvas id for diving deeper into this subgraph" },
        ...canvasProp,
        ...geom,
      },
      required: ["title"],
    },
    run: (a) => create("group", a, a.details ?? "", a.title, {
      subtitle: a.subtitle, color: a.color, meta: a.meta, children: a.children,
      parentId: a.parent_id, collapsed: a.collapsed, subCanvasId: a.sub_canvas_id,
    }),
  },
  {
    name: "create_note",
    description: "Add a markdown sticky note — annotations, decisions, open questions, explanations next to boards.",
    inputSchema: {
      type: "object",
      properties: { text: { type: "string", description: "Markdown" }, title: { type: "string" }, ...canvasProp, ...geom },
      required: ["text"],
    },
    run: (a) => create("note", a, a.text, a.title ?? "Note"),
  },
  {
    name: "get_node",
    description: "Get one item's full content (HTML / Mermaid / markdown) and metadata, including how many previous versions exist.",
    inputSchema: { type: "object", properties: { id: { type: "string" }, node_id: { type: "string", description: "Alias for id" } } },
    run: async (a) => {
      const id = a.id ?? a.node_id;
      if (!id) throw new Error("id (or node_id) is required");
      const n = await api("GET", `/api/nodes/${encodeURIComponent(id)}`);
      const { history, content, ...meta } = n;
      return `${JSON.stringify({ ...meta, versions: history.length + 1 })}\n--- content ---\n${content}`;
    },
  },
  {
    name: "update_node",
    description:
      "Change an item. Either pass full `content`, or `edits` (exact find/replace pairs applied in order — cheaper for small " +
      "changes to big HTML). Also moves/resizes/renames. Previous content is kept as a version the user can restore.",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string" },
        node_id: { type: "string", description: "Alias for id" },
        title: { type: "string" },
        subtitle: { type: "string" },
        group: { type: "string" },
        color: { type: "string" },
        meta: { type: "string" },
        parent_id: { type: "string", description: "Assign/change parent group id (pass empty string to ungroup)" },
        collapsed: { type: "boolean", description: "Collapse or expand a group subgraph" },
        sub_canvas_id: { type: "string", description: "Link/unlink a drill-down child canvas id" },
        children: { type: "array", items: { type: "string" }, description: "For group nodes: replace member child node ids" },
        content: { type: "string", description: "Full replacement content" },
        edits: {
          type: "array",
          items: { type: "object", properties: { find: { type: "string" }, replace: { type: "string" } }, required: ["find", "replace"] },
        },
        ...geom,
      },
    },
    run: async (a) => {
      const id = encodeURIComponent(a.id ?? a.node_id);
      if (!a.id && !a.node_id) throw new Error("id (or node_id) is required");
      let content: string | undefined = a.content;
      if (a.edits?.length) {
        content ??= (await api("GET", `/api/nodes/${id}`)).content as string;
        for (const [i, e] of a.edits.entries()) {
          const at = content!.indexOf(e.find);
          if (at < 0) throw new Error(`edit #${i + 1}: "find" text not found; nothing was changed`);
          content = content!.slice(0, at) + e.replace + content!.slice(at + e.find.length);
        }
      }
      const n = await api("PATCH", `/api/nodes/${id}`, {
        title: a.title, subtitle: a.subtitle, group: a.group, color: a.color, meta: a.meta,
        parentId: a.parent_id, collapsed: a.collapsed, subCanvasId: a.sub_canvas_id, children: a.children,
        content, x: a.x, y: a.y, w: a.width, h: a.height,
      });
      return `Updated "${n.title}" (id=${n.id}, version ${n.history.length + 1}) at (${n.x}, ${n.y}) size ${n.w}x${n.h}.`;
    },
  },
  {
    name: "set_ui_state",
    description:
      "Push new state into a live HTML app/UI node (created with create_ui). The running app receives it immediately via " +
      "canvas.on('state', …) and it is stored with the node. Use `merge: true` to shallow-merge into the existing object, " +
      "or omit it to replace the whole state. Pass state: null to clear.",
    inputSchema: {
      type: "object",
      properties: {
        node_id: { type: "string" },
        id: { type: "string", description: "Alias for node_id" },
        state: { description: "Any JSON value (object, array, string…). null clears it." },
        merge: { type: "boolean", description: "Shallow-merge into the current object state instead of replacing." },
      },
    },
    run: async (a) => {
      const id = encodeURIComponent(a.node_id ?? a.id);
      if (!a.node_id && !a.id) throw new Error("node_id (or id) is required");
      let state = a.state ?? null;
      if (a.merge && state && typeof state === "object" && !Array.isArray(state)) {
        const cur = (await api("GET", `/api/nodes/${id}`)).state;
        state = { ...(cur && typeof cur === "object" && !Array.isArray(cur) ? cur : {}), ...state };
      }
      const n = await api("PATCH", `/api/nodes/${id}`, { state });
      const size = JSON.stringify(n.state ?? null).length;
      return `Set state on "${n.title}" (${n.id}) — ${size} bytes. View: ${viewUrl(n.canvasId, n.id, sessionOf(a))}`;
    },
  },
  {
    name: "set_shared_state",
    description:
      "Write keys of a canvas's shared state: the store every UI board on that canvas reads with canvas.shared and " +
      "watches with canvas.shared.on(key). Boards see the change live. A value of null removes its key; " +
      "replace: true removes every key not given. Keys are strings (namespace them, e.g. 'filters.region').",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        values: { type: "object", description: "key → JSON value; null removes the key." },
        replace: { type: "boolean", description: "Remove every key not in `values` (default false: only the given keys change)." },
      },
      required: ["values"],
    },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const r = await api("PATCH", `/api/canvases/${encodeURIComponent(canvas)}/shared`, { values: a.values, replace: a.replace === true });
      const set = Object.keys(r.values ?? {});
      const removed = r.deleted ?? [];
      if (!set.length && !removed.length) return `Shared state of "${canvas}" already had those values (rev ${r.rev}).`;
      return `Shared state of "${canvas}" is now rev ${r.rev}` +
        (set.length ? `; set ${set.join(", ")}` : "") + (removed.length ? `; removed ${removed.join(", ")}` : "") + ".";
    },
  },
  {
    name: "get_shared_state",
    description:
      "Read a canvas's shared state (what its UI boards share through canvas.shared): every key, or only the keys asked for. " +
      "This is where boards keep what the user picked, typed or filtered, so read it when the user says they set something up.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        keys: { type: "array", items: { type: "string" }, description: "Only these keys (default: all)." },
      },
    },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const r = await api("GET", `/api/canvases/${encodeURIComponent(canvas)}/shared`);
      let values = r.values ?? {};
      if (Array.isArray(a.keys) && a.keys.length) {
        values = Object.fromEntries(a.keys.map(String).filter((k: string) => k in values).map((k: string) => [k, values[k]]));
      }
      return JSON.stringify({ canvas, rev: r.rev, values }, null, 2);
    },
  },
  {
    name: "get_ui_events",
    description:
      "Read the actions people took inside interactive canvas UIs (canvas.emit from create_ui apps), oldest first: " +
      "type, payload, node and timestamp. This is how you learn what the user clicked, typed or submitted — e.g. 'user " +
      "chose plan=pro seats=25'. Filter by canvas or node; `since` returns only events newer than that event id; " +
      "`clear: true` consumes the returned events so they aren't read twice.",
    inputSchema: {
      type: "object",
      properties: {
        canvas: { type: "string", description: 'Only events from this canvas (default: all canvases).' },
        node_id: { type: "string", description: "Only events from this UI node." },
        id: { type: "string", description: "Alias for node_id" },
        since: { type: "number", description: "Only events with id greater than this (use the last id you saw)." },
        limit: { type: "number", description: "Max events to return (default 50, max 200)." },
        clear: { type: "boolean", description: "Remove the returned events from the log." },
      },
    },
    run: async (a) => {
      const q = new URLSearchParams();
      if (a.canvas) q.set("canvas", a.canvas);
      if (a.node_id ?? a.id) q.set("node", a.node_id ?? a.id);
      if (a.since !== undefined) q.set("since", String(a.since));
      if (a.limit !== undefined) q.set("limit", String(a.limit));
      if (a.clear) q.set("clear", "1");
      const list = await api("GET", `/api/ui-events${q.size ? `?${q}` : ""}`);
      if (!list.length) return a.since !== undefined ? `No new UI events since #${a.since}.` : "No UI events yet.";
      const lines = list.map((e: any) =>
        `#${e.id} ${e.at} canvas=${e.canvasId} node=${e.nodeId} type=${e.type} payload=${JSON.stringify(e.payload)}`,
      );
      return `${lines.length} event(s):\n${lines.join("\n")}`;
    },
  },
  {
    name: "get_annotations",
    description:
      "Read what the user marked up for you on a canvas (Annotate mode → Send to agent): comment pins, text labels, pen strokes, arrows and boxes. " +
      "Each mark has an id, kind, status, the board it sits on (nodeId) and its position on that board, plus the user's text. " +
      "status: active (default: open + sent) | open (not sent yet) | sent | resolved | all. Pass batch_id (from the notification) to read one send. " +
      "With include_image: true you also get a picture of the marked area with the marks drawn on it. " +
      "When you have acted on them, call resolve_annotations.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        batch_id: { type: "string", description: "Only the marks of this send (the batch id from the notification)." },
        status: { type: "string", enum: ["active", "open", "sent", "resolved", "all"] },
        include_image: { type: "boolean", description: "Also capture a PNG of the marked area with the marks on it (default false)." },
      },
    },
    run: async (a) => {
      const canvas = await resolveCanvas(a);
      const status = a.status || "active";
      const c = await api("GET", `/api/canvases/${encodeURIComponent(canvas)}`);
      let list: any[] = await api("GET", `/api/canvases/${encodeURIComponent(canvas)}/annotations?status=${encodeURIComponent(status)}`);
      if (a.batch_id) {
        const batch = (c.annotationBatches ?? []).find((b: any) => b.id === a.batch_id);
        if (!batch) throw new Error(`batch "${a.batch_id}" not found on canvas "${canvas}"`);
        const ids = new Set(batch.annotationIds);
        list = list.filter((x) => ids.has(x.id));
      }
      if (!list.length) return `No ${status === "active" ? "open or sent" : status} annotations on canvas "${c.name}" (${canvas}).`;
      const byId = new Map<string, any>(c.nodes.map((n: any) => [n.id, n]));
      const lines = list.map((x) => {
        const n = x.nodeId ? byId.get(x.nodeId) : null;
        const where = n
          ? `on "${n.title}" (node ${n.id}) at (${Math.round(x.x)}, ${Math.round(x.y)}) of the board`
          : `on the canvas at (${Math.round(x.ax)}, ${Math.round(x.ay)})`;
        const what = x.kind === "pin" || x.kind === "text"
          ? `${x.kind} ${JSON.stringify(x.text)}`
          : x.kind === "rect" ? `box ${Math.round(x.w)}x${Math.round(x.h)}`
          : x.kind === "arrow" ? `arrow to (${Math.round(x.x + x.dx)}, ${Math.round(x.y + x.dy)})`
          : `pen stroke (${x.points.length / 2} points)`;
        return `- ${x.id} [${x.status}] ${what} ${where}${x.reply ? ` — your reply: ${JSON.stringify(x.reply)}` : ""}`;
      });
      const text = `${list.length} annotation(s) on canvas "${c.name}" (${canvas}):\n${lines.join("\n")}`;
      if (!a.include_image) return text;
      await ensureServer();
      const box = annotationBox(list, byId);
      const shot = await captureScreenshot({ baseUrl: BASE, canvasId: canvas, box, width: 1280, height: 800, preferOpenTab: false });
      return [
        { type: "image", data: shot.png.toString("base64"), mimeType: "image/png" },
        {
          type: "text",
          text: `${text}\n\nThe image shows the marked area with the marks on it: canvas box x=${Math.round(box.x)} y=${Math.round(box.y)} w=${Math.round(box.w)} h=${Math.round(box.h)}.`,
        },
      ];
    },
  },
  {
    name: "resolve_annotations",
    description:
      "Mark annotations as done — they disappear from the user's canvas. Optionally leave a short reply, which the user sees when they click the mark. " +
      "Call this after you have acted on what the user marked.",
    inputSchema: {
      type: "object",
      properties: {
        ids: { type: "array", items: { type: "string" }, description: "Annotation ids (from get_annotations)." },
        reply: { type: "string", description: "Optional short answer shown on the marks, e.g. 'made the button primary'." },
      },
      required: ["ids"],
    },
    run: async (a) => {
      const ids = Array.isArray(a.ids) ? a.ids.map(String) : [];
      if (!ids.length) throw new Error("ids is required");
      const r = await api("POST", "/api/annotations/resolve", { ids, reply: a.reply });
      const missing = ids.length - r.resolved.length;
      return `Resolved ${r.resolved.length} annotation(s)${missing ? ` (${missing} not found or already resolved)` : ""}.`;
    },
  },
  {
    name: "uml_class",
    description:
      "Define a class, interface or enum on a UML canvas (create_canvas with mode='uml'). Calling it again with the same name replaces the definition. " +
      "Attributes are strings like '+ id: string', 'items: OrderItem[]', 'note?: string' (optional) or 'x, y: number' (several at once); " +
      "operations like 'place(item: Item, qty?: number): Order' or 'abstract run()'. Names are plain identifiers (no dots). " +
      "Lines that can't be read are left out and listed in the reply. " +
      "Pass x/y to place the box, or leave them out to auto-place it in the next grid cell.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        name: { type: "string" },
        kind: { type: "string", enum: ["class", "interface", "enum"] },
        stereotype: { type: "string", description: 'e.g. "abstract"' },
        attributes: { type: "array", items: { type: "string" } },
        operations: { type: "array", items: { type: "string" } },
        values: { type: "array", items: { type: "string" }, description: "Enum literals." },
        x: { type: "number" },
        y: { type: "number" },
      },
      required: ["name"],
    },
    run: async (a) => {
      const c = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/classes`, a);
      const rejected: string[] = Array.isArray(c.rejected) ? c.rejected : [];
      return `${c.created ? "Created" : "Updated"} ${c.kind} "${c.name}" (id=${c.id}) at (${c.x}, ${c.y}): ${c.attributes.length} attribute(s), ${c.operations.length} operation(s)${c.values.length ? `, ${c.values.length} enum value(s)` : ""}.` +
        (rejected.length
          ? `\nLeft out ${rejected.length} line(s) that could not be read — fix and call uml_class again:\n${rejected.map((r) => `- ${r}`).join("\n")}`
          : "");
    },
  },
  {
    name: "uml_relation",
    description:
      "Relate two classes on a UML canvas (by name or id). kind: association (default) | inheritance (from extends to) | " +
      "realization (from implements to) | composition (from owns to) | aggregation (from has to) | dependency (from uses to). " +
      "Multiplicities are UML strings: '1', '0..1', '0..*', '1..*'. Re-relating the same pair with the same kind updates it. " +
      "from and to may be the same class (a recursive structure, e.g. a tree node's children); it is drawn as a loop.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        from: { type: "string" },
        to: { type: "string" },
        kind: { type: "string", enum: ["association", "inheritance", "realization", "composition", "aggregation", "dependency"] },
        name: { type: "string", description: "Label on the line." },
        from_mult: { type: "string" },
        to_mult: { type: "string" },
        from_role: { type: "string" },
        to_role: { type: "string", description: "Role name; also the field name in generated code." },
      },
      required: ["from", "to"],
    },
    run: async (a) => {
      const r = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/relations`, a);
      return `${r.created ? "Created" : "Updated"} ${r.kind} ${a.from} → ${a.to} (id=${r.id}).`;
    },
  },
  {
    name: "uml_remove",
    description:
      "Remove one element of a UML model: a class (with its relations and state machine), a relation, a state (with its " +
      "transitions), a transition, a sequence, a message (fragments around it keep covering the same messages) or a fragment. " +
      "Classes, states and sequences can be given by name; the others by id (see get_uml).",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        kind: { type: "string", enum: ["class", "relation", "state", "transition", "sequence", "message", "fragment"] },
        id: { type: "string", description: "Id, or the name of a class, state or sequence." },
      },
      required: ["kind", "id"],
    },
    run: async (a) => {
      const canvas = encodeURIComponent(await resolveCanvas(a));
      const path = { class: "classes", relation: "relations", state: "states", transition: "transitions", sequence: "sequences", message: "messages", fragment: "fragments" }[a.kind as string];
      if (!path) throw new Error("kind must be class, relation, state, transition, sequence, message or fragment");
      const r = await api("DELETE", `/api/canvases/${canvas}/uml/${path}/${encodeURIComponent(a.id)}`);
      return `Removed ${r.removed ?? `${a.kind} ${a.id}`}.`;
    },
  },
  {
    name: "uml_state",
    description:
      "Add a state to a state machine on a UML canvas. Pass `class` to make it the state machine of that class; omit it for a standalone machine. " +
      "Exactly one state per machine can be initial; `final` marks a terminal state. entry/exit/do are optional action strings.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        name: { type: "string" },
        class: { type: "string", description: "Class (name or id) whose state machine this state belongs to." },
        entry: { type: "string" },
        exit: { type: "string" },
        do: { type: "string" },
        initial: { type: "boolean" },
        final: { type: "boolean" },
        x: { type: "number" },
        y: { type: "number" },
      },
      required: ["name"],
    },
    run: async (a) => {
      const s = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/states`, a);
      return `Added state "${s.name}" (id=${s.id})${s.classId ? ` to the state machine of class ${s.classId}` : ""}.`;
    },
  },
  {
    name: "uml_transition",
    description: "Add a transition between two states of the same state machine: event [guard] / action.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        from: { type: "string" },
        to: { type: "string" },
        event: { type: "string" },
        guard: { type: "string", description: "Condition, without the brackets." },
        action: { type: "string" },
      },
      required: ["from", "to"],
    },
    run: async (a) => {
      const t = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/transitions`, a);
      return `Added transition ${a.from} → ${a.to}${t.event ? ` on ${t.event}` : ""} (id=${t.id}).`;
    },
  },
  {
    name: "uml_sequence",
    description:
      "Create an interaction (sequence) diagram on a UML canvas, or add lifelines to an existing one. " +
      "Lifelines are names, or { name, class } objects to tie them to classes in the model.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        name: { type: "string", description: "Scenario name, e.g. 'Checkout'." },
        lifelines: { type: "array", items: { type: ["string", "object"] }, description: 'e.g. ["Client", "API"] or [{ "name": "API", "class": "OrderService" }]' },
      },
      required: ["name", "lifelines"],
    },
    run: async (a) => {
      const q = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/sequences`, a);
      return `${q.created ? "Created" : "Updated"} sequence "${q.name}" (id=${q.id}) with ${q.lifelines.length} lifeline(s): ${q.lifelines.map((l: any) => l.name).join(", ")}.`;
    },
  },
  {
    name: "uml_message",
    description:
      "Append a message to a sequence diagram: from one lifeline to another (by name or id). kind: sync (default) | async | return. " +
      "Messages are ordered by the order you add them; use uml_fragment to group them.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        sequence: { type: "string", description: "Sequence name or id." },
        from: { type: "string" },
        to: { type: "string" },
        name: { type: "string", description: "Message label, e.g. 'placeOrder(cart)'." },
        kind: { type: "string", enum: ["sync", "async", "return"] },
      },
      required: ["sequence", "from", "to", "name"],
    },
    run: async (a) => {
      const msg = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/sequences/${encodeURIComponent(a.sequence)}/messages`, a);
      return `Added ${msg.kind} message "${msg.name}" ${a.from} → ${a.to} (id=${msg.id}).`;
    },
  },
  {
    name: "uml_fragment",
    description:
      "Group messages of a sequence diagram in a combined fragment: kind alt | loop | opt | par, with a guard and the 0-based indexes of the first and last message it covers.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        sequence: { type: "string" },
        kind: { type: "string", enum: ["alt", "loop", "opt", "par"] },
        guard: { type: "string", description: "Condition, e.g. 'payment succeeds'." },
        from: { type: "number", description: "Index of the first message (0-based)." },
        to: { type: "number", description: "Index of the last message (inclusive)." },
      },
      required: ["sequence", "kind", "from", "to"],
    },
    run: async (a) => {
      const f = await api("POST", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/sequences/${encodeURIComponent(a.sequence)}/fragments`, a);
      return `Added ${f.kind} fragment over messages ${f.from}–${f.to}${f.guard ? ` [${f.guard}]` : ""} (id=${f.id}).`;
    },
  },
  {
    name: "get_uml",
    description: "Read the UML model of a canvas: classes (attributes, operations, enum values), relations, state machines (states, transitions) and sequences (lifelines, messages, fragments).",
    inputSchema: { type: "object", properties: { ...canvasProp } },
    run: async (a) => {
      const model = await api("GET", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml`);
      if (!model.classes.length && !model.states.length && !model.sequences.length) return "This canvas has an empty UML model. Use uml_class, uml_relation, uml_state, uml_transition, uml_sequence, uml_message.";
      return JSON.stringify(model, null, 2);
    },
  },
  {
    name: "uml_generate_code",
    description:
      "Generate code from the UML model of a canvas: language 'typescript' (default) or 'python'. " +
      "Classes, interfaces and enums become types; relations become fields, extends and implements; state machines become a state union plus a transition table; sequences become a comment.",
    inputSchema: {
      type: "object",
      properties: {
        ...canvasProp,
        language: { type: "string", enum: ["typescript", "python"] },
      },
    },
    run: async (a) => {
      const lang = a.language === "python" ? "python" : "typescript";
      const r = await api("GET", `/api/canvases/${encodeURIComponent(await resolveCanvas(a))}/uml/code?lang=${lang}`);
      return `\`\`\`${lang}\n${r.code}\n\`\`\``;
    },
  },
  {
    name: "delete_node",
    description: "Delete an item (and its arrows).",
    inputSchema: { type: "object", properties: { id: { type: "string" }, node_id: { type: "string", description: "Alias for id" } } },
    run: async (a) => {
      const id = a.id ?? a.node_id;
      if (!id) throw new Error("id (or node_id) is required");
      await api("DELETE", `/api/nodes/${encodeURIComponent(id)}`);
      return `Deleted ${id}.`;
    },
  },
  {
    name: "connect",
    description: "Draw an arrow between two items on the same canvas, e.g. screen flow (login → dashboard) or diagram → mockup.",
    inputSchema: {
      type: "object",
      properties: { from: { type: "string" }, to: { type: "string" }, label: { type: "string" } },
      required: ["from", "to"],
    },
    run: async (a) => { const e = await api("POST", `/api/canvases/_/edges`, a); return `Connected ${a.from} → ${a.to} (edge id=${e.id}).`; },
  },
  {
    name: "disconnect",
    description: "Remove an arrow by edge id.",
    inputSchema: { type: "object", properties: { edge_id: { type: "string" } }, required: ["edge_id"] },
    run: async (a) => { await api("DELETE", `/api/edges/${encodeURIComponent(a.edge_id)}`); return `Removed ${a.edge_id}.`; },
  },
  {
    name: "focus",
    description: "Pan the user's open canvas view to an item (or the whole canvas) to draw their attention to it.",
    inputSchema: { type: "object", properties: { node_id: { type: "string" }, ...canvasProp } },
    run: async (a) => {
      let canvas = await resolveCanvas(a);
      if (a.node_id) canvas = (await api("GET", `/api/nodes/${encodeURIComponent(a.node_id)}`)).canvasId;
      const r = await api("POST", `/api/canvases/${encodeURIComponent(canvas)}/focus`, { nodeId: a.node_id });
      return r.viewers ? `Focused ${r.viewers} open view(s).` : `Nobody has the canvas open. Ask the user to open ${viewUrl(canvas, a.node_id, sessionOf(a))}`;
    },
  },
  {
    name: "screenshot",
    description:
      "Capture a PNG screenshot of a canvas (or a single item by node_id) and return it as an MCP image block alongside " +
      "metadata. By default (prefer_open_tab=true), attaches via Playwright CDP to an already-open canvas tab (probes " +
      "CANVAS_CDP_URL or localhost:9222/9223/9229) so you see the user's live view; falls back to headless Playwright " +
      "if no open tab is reachable.",
    inputSchema: {
      type: "object",
      properties: {
        canvas: { type: "string", description: 'Canvas id. When omitted: uses whatever canvas is active in an open tab, or "main" in headless mode.' },
        node_id: { type: "string", description: "Optional node id to capture just that item (auto-resolves its canvas)." },
        width: { type: "number", description: "Viewport width in px for headless capture (default 1440)." },
        height: { type: "number", description: "Viewport height in px for headless capture (default 900)." },
        prefer_open_tab: { type: "boolean", description: "Attach to an already-open browser tab over CDP first (default true). Set false to force a fresh headless capture." },
        cdp_url: { type: "string", description: "Optional explicit CDP endpoint (e.g. http://127.0.0.1:9222)." },
      },
    },
    run: async (a) => {
      await ensureServer();
      let canvasId: string | undefined = a.canvas || (sessionOf(a) ? await resolveCanvas(a) : undefined);
      let nodeTitle: string | undefined;
      let nodeType: string | undefined;
      if (a.node_id) {
        const n = await api("GET", `/api/nodes/${encodeURIComponent(a.node_id)}`);
        canvasId = n.canvasId;
        nodeTitle = n.title;
        nodeType = n.type;
      } else if (canvasId) {
        await api("GET", `/api/canvases/${encodeURIComponent(canvasId)}`);
      }

      const shot = await captureScreenshot({
        baseUrl: BASE,
        canvasId,
        nodeId: a.node_id,
        width: a.width,
        height: a.height,
        preferOpenTab: a.prefer_open_tab !== false,
        cdpUrl: a.cdp_url,
      });

      const canvasInfo = await api("GET", `/api/canvases/${encodeURIComponent(shot.canvasId)}`).catch(() => null);
      const parts = [
        `Canvas: ${shot.canvasId}${canvasInfo?.name ? ` ("${canvasInfo.name}")` : ""}`,
        shot.nodeId ? `Node: ${shot.nodeId}${nodeTitle ? ` (${nodeType}: "${nodeTitle}")` : ""}` : "Scope: full canvas viewport",
        `Source: ${shot.source}${shot.cdpUrl ? ` via ${shot.cdpUrl}` : ""}`,
        `Viewport: ${shot.viewport.width}x${shot.viewport.height}`,
        `URL: ${shot.url}`,
      ];
      return [
        { type: "image", data: shot.png.toString("base64"), mimeType: "image/png" },
        { type: "text", text: parts.join(" · ") },
      ];
    },
  },
];

/** World-space box that contains the given marks and the boards they sit on. */
function annotationBox(list: any[], byId: Map<string, any>) {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  const add = (x: number, y: number) => {
    minX = Math.min(minX, x); minY = Math.min(minY, y);
    maxX = Math.max(maxX, x); maxY = Math.max(maxY, y);
  };
  for (const a of list) {
    const n = a.nodeId ? byId.get(a.nodeId) : null;
    const ox = n ? n.x + a.x : a.ax, oy = n ? n.y + a.y : a.ay;
    add(ox, oy);
    if (a.kind === "rect") add(ox + a.w, oy + a.h);
    else if (a.kind === "arrow") add(ox + a.dx, oy + a.dy);
    else if (a.kind === "stroke") {
      for (let i = 0; i + 1 < a.points.length; i += 2) add(ox + a.points[i], oy + a.points[i + 1]);
    }
    if (n) { add(n.x, n.y); add(n.x + n.w, n.y + n.h); } // show the board the mark is on
  }
  const pad = 60;
  return { x: minX - pad, y: minY - pad, w: Math.max(200, maxX - minX + pad * 2), h: Math.max(150, maxY - minY + pad * 2) };
}

const INSTRUCTIONS = `Agent Canvas: a shared canvas the user watches live in the browser (${BASE}) with four modes: board, diagram, ui, and uml.
Use it whenever a picture or live control beats prose:
- Interactive UIs (dockable workspace): create_canvas with mode="ui" for a non-infinite workspace where boards dock into resizable splits and tabs. Use create_ui to build real app boards whose JS runs live and talks back — persistent state via canvas.state, and user actions via canvas.emit, which you read with get_ui_events. Push data into a running UI with set_ui_state. Boards on one canvas share state through canvas.shared (the agent writes it with set_shared_state and reads it with get_shared_state), so several boards can work as one app. Best for controls the human will actually use: settings panels, calculators, filters, approval gates, dashboards, small tools. Read get_ui_events when the user says they "tried it" / "picked one" / "filled it in". Under a host that understands notifications/composer/event (composer), what the user does in a UI card also reaches you unasked, as a notice.
- Interactive click-through diagrams (repo maps, system architectures): create_canvas with mode="diagram", add connected nodes via create_card + connect, wrap related nodes into collapsible subgraphs with create_group(children=[...]), link deeper drill-down canvases via sub_canvas_id, and optionally attach guided walkthroughs via set_canvas_mode(flows).
- UI mockups & workflows: mode="board" (infinite canvas) with create_html_board (rendered live in sandboxed iframes), create_diagram (Mermaid), and create_note (annotations).
- Annotations: in Annotate mode the user pins comments and draws on the canvas, then presses "Send to agent" — you get a notice. Read the marks with get_annotations (include_image: true gives you a picture of the marked area with the marks on it), do what they ask, then call resolve_annotations with a short reply so the user sees it is done.
- UML models (class diagrams, state machines, sequence diagrams): create_canvas with mode="uml", then uml_class, uml_relation, uml_state, uml_transition, uml_sequence, uml_message and uml_fragment build the model (uml_remove takes elements out); read it back with get_uml and turn it into code with uml_generate_code (TypeScript or Python). The user sees the diagrams live and can drag the boxes around.
- Peer canvases: link_canvases relates two canvases laterally (shown in the ⧉ dock in the UI), while sub_canvas_id is for parent/child drill-down.
- Sessions: every tool call works in the workspace of the calling session (its id comes from the host, or pass \`session\`); canvases of different sessions never mix, and the "View:" URL you get back carries ?session=<id> so the user opens the right workspace. list_canvases with all_sessions: true shows every workspace.
- Portable snapshots: export_bundle writes a canvas and everything connected to it as one .acanvas file (a zip); import_bundle opens one as new canvases. The user has ⤓/⤒ buttons for the same thing. save_canvases_to_folder / load_canvases_from_folder still handle loose .canvas.json files.
- Visual QA: call screenshot (by canvas or node_id) to inspect rendered mockups and diagrams as a PNG image.
Before reworking a canvas, call get_canvas: notes with author "user" are the human's feedback, and viewer.focusedNodeId is the board they are looking at right now.
Prefer one canvas per project/topic (create_canvas), and tell the user the view URL.`;

// ---- JSON-RPC over stdio ------------------------------------------------------
const send = (msg: object) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");

// ---- telling the agent what the user did ---------------------------------------
// A host that runs several sessions (composer) names the calling session in
// `params._meta["composer/session"]`. We remember which session last touched each canvas, and when
// the user acts inside a UI card we send `notifications/composer/event` naming that session (or no
// session: the host then picks the last caller). Hosts that don't know the notification ignore it.
// ---- sessions -------------------------------------------------------------------
// A session is a workspace of canvases, named by an id that also appears in the browser URL (?session=<id>).
// Which session a tool call belongs to: an explicit `session` argument, else the host's
// `params._meta["composer/session"]`, else OPENCODE_SESSION_ID, else the default workspace (no session).
const SESSION_META = "composer/session";
const ENV_SESSION = (process.env.OPENCODE_SESSION_ID ?? "").trim() || undefined;
const canvasSession = new Map<string, string>(); // canvas id -> session that last used it (for default-workspace canvases)
let lastSession: string | undefined;
// The workspace of each tool call, keyed by its arguments object. Calls can run at the same time, so it is
// fixed when the call arrives, not read from a global that the next call may already have changed.
const callSessions = new WeakMap<object, string | undefined>();

function sessionOf(a: Args): string | undefined {
  const explicit = typeof a?.session === "string" ? a.session.trim() : "";
  if (explicit) return explicit;
  return a && typeof a === "object" && callSessions.has(a) ? callSessions.get(a) : ENV_SESSION;
}

/** The canvas a tool acts on: the given one, else the "main" canvas of the caller's session. */
async function resolveCanvas(a: Args): Promise<string> {
  const explicit = typeof a?.canvas === "string" ? a.canvas.trim() : "";
  if (explicit) return explicit;
  const session = sessionOf(a);
  if (!session) return "main";
  // Asked every time (a local call): the main canvas can be deleted and made again under another id.
  try {
    return (await api("GET", `/api/canvases/default?session=${encodeURIComponent(session)}`)).id;
  } catch (e: any) {
    // An older canvas server has no such route and reads "default" as a canvas id: use the shared main canvas.
    if (/not found/i.test(e?.message ?? "")) return "main";
    throw e;
  }
}

/** Note the calling session, and return the call's arguments tied to it. */
function noteCaller(params: any): Args {
  const host = params?._meta?.[SESSION_META] ?? params?._meta?.["opencode/session"];
  let session = ENV_SESSION;
  if (typeof host === "string" && host.trim()) {
    lastSession = host.trim();
    session = lastSession;
  }
  const args = params?.arguments && typeof params.arguments === "object" ? params.arguments : {};
  callSessions.set(args, session);
  for (const key of ["canvas_id", "canvas", "canvasId"]) {
    if (typeof args[key] === "string" && lastSession) canvasSession.set(args[key], lastSession);
  }
  return args;
}

async function nodeTitle(nodeId: string): Promise<string | undefined> {
  try { return (await api("GET", `/api/nodes/${encodeURIComponent(nodeId)}`)).title; } catch { return undefined; }
}

async function forwardUiEvent(ev: { canvasId: string; nodeId: string; session?: string; event: { type: string; payload: unknown; at: string } }) {
  const session = ev.session ?? canvasSession.get(ev.canvasId);
  if (!session && !lastSession) return; // nobody to tell
  const title = await nodeTitle(ev.nodeId);
  send({
    method: "notifications/composer/event",
    params: {
      ...(session ? { session } : {}),
      text: `the user did "${ev.event.type}" in ${title ? `"${title}"` : `node ${ev.nodeId}`} (canvas ${ev.canvasId}, node ${ev.nodeId})`,
      data: { canvasId: ev.canvasId, nodeId: ev.nodeId, session: session ?? null, type: ev.event.type, payload: ev.event.payload, at: ev.event.at },
    },
  });
}

/** The user pressed "Send to agent" in Annotate mode: tell the session that owns the canvas. */
async function forwardAnnotations(ev: { canvasId: string; session?: string; batch: { id: string; annotationIds: string[]; message: string } }) {
  const session = ev.session ?? canvasSession.get(ev.canvasId);
  if (!session && !lastSession) return; // nobody to tell
  const canvas = await api("GET", `/api/canvases/${encodeURIComponent(ev.canvasId)}`).catch(() => null);
  const ids = new Set(ev.batch.annotationIds);
  const marks = (canvas?.annotations ?? []).filter((a: any) => ids.has(a.id));
  const titles = new Map<string, string>((canvas?.nodes ?? []).map((n: any) => [n.id, n.title]));
  const summary = marks.map((a: any) => {
    const on = a.nodeId && titles.get(a.nodeId) ? ` on "${titles.get(a.nodeId)}"` : "";
    return a.kind === "pin" || a.kind === "text" ? `${a.kind} ${JSON.stringify(a.text)}${on}` : `a ${a.kind}${on}`;
  }).join("; ");
  send({
    method: "notifications/composer/event",
    params: {
      ...(session ? { session } : {}),
      text: `the user sent ${marks.length} annotation(s) on canvas "${canvas?.name ?? ev.canvasId}": ${summary}` +
        `${ev.batch.message ? ` — note: ${ev.batch.message}` : ""}. ` +
        `Read them with get_annotations (include_image: true for a picture of the marked area) and mark them done with resolve_annotations.`,
      data: { canvasId: ev.canvasId, session: session ?? null, batchId: ev.batch.id, annotationIds: ev.batch.annotationIds, message: ev.batch.message },
    },
  });
}

// Follows the canvas server's event stream for as long as this process lives, reconnecting when it drops.
let following = false;
async function followEvents() {
  if (following) return;
  following = true;
  for (;;) {
    try {
      await ensureServer();
      const res = await fetch(`${BASE}/api/events`);
      if (!res.ok || !res.body) throw new Error(`events: ${res.status}`);
      const decoder = new TextDecoder();
      let buf = "";
      for await (const chunk of res.body) {
        buf += decoder.decode(chunk, { stream: true });
        let cut;
        while ((cut = buf.indexOf("\n\n")) >= 0) {
          const frame = buf.slice(0, cut);
          buf = buf.slice(cut + 2);
          const data = frame.split("\n").filter((l) => l.startsWith("data: ")).map((l) => l.slice(6)).join("\n");
          if (!data) continue;
          let ev: any;
          try { ev = JSON.parse(data); } catch { continue; }
          if (ev.kind === "ui-event") forwardUiEvent(ev).catch((e) => log("event:", e.message));
          if (ev.kind === "annotations") forwardAnnotations(ev).catch((e) => log("annotations:", e.message));
        }
      }
    } catch (e: any) {
      log("event stream:", e.message);
    }
    // The stream ended: the server may be gone, so check (and restart it) before reconnecting.
    serverGone();
    await Bun.sleep(1000);
  }
}

async function handle(msg: any) {
  const { id, method, params } = msg;
  if (id === undefined) return; // notification
  switch (method) {
    case "initialize":
      ensureServer().catch((e) => log(e.message));
      followEvents();
      return send({
        id,
        result: {
          protocolVersion: params?.protocolVersion ?? "2025-06-18",
          capabilities: { tools: {} },
          serverInfo: { name: "agent-canvas", version: "0.1.0" },
          instructions: INSTRUCTIONS,
        },
      });
    case "ping":
      return send({ id, result: {} });
    case "tools/list":
      return send({ id, result: { tools: tools.map(({ run, ...t }) => t) } });
    case "tools/call": {
      const args = noteCaller(params);
      const tool = tools.find((t) => t.name === params?.name);
      if (!tool) return send({ id, error: { code: -32602, message: `unknown tool ${params?.name}` } });
      try {
        const out = await tool.run(args);
        const content: ContentBlock[] = typeof out === "string" ? [{ type: "text", text: out }] : out;
        return send({ id, result: { content } });
      } catch (e: any) {
        return send({ id, result: { content: [{ type: "text", text: `Error: ${e.message}` }], isError: true } });
      }
    }
    default:
      return send({ id, error: { code: -32601, message: `method not found: ${method}` } });
  }
}

createInterface({ input: process.stdin }).on("line", (line) => {
  if (!line.trim()) return;
  let msg: any;
  try { msg = JSON.parse(line); } catch { return send({ id: null, error: { code: -32700, message: "parse error" } }); }
  handle(msg).catch((e) => log(e));
});
process.stdin.on("end", () => process.exit(0));
