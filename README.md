# Agent Canvas

A Rust infinite canvas and interactive workspace that an AI agent draws on through MCP, and that you watch and edit live on the desktop or in a browser.

- **Native desktop viewer (`canvas-ui`)**: built in Rust with `egui`/`eframe`, `aether-components`, and `aether-lua-ui` (no browser required).
- **UI mode (`mode: "ui"`)**: a dedicated non-infinite workspace mode alongside **Board**, **Diagram**, and **UML**, with **dockable boards** (resizable horizontal/vertical splits, tabbed panes, maximize/restore, and minimized dock shelf). Interactive boards run **Lua 5.4** scripts live in egui with persistent state (`canvas.state`), shared canvas state (`canvas.shared`), and events back to the agent (`canvas.emit`).
- **HTML boards & Mermaid diagrams**: HTML+CSS UI mockups and Mermaid diagrams are rendered asynchronously to 2× DPR cached PNG textures via warm headless Chromium (`canvas-render`) and displayed natively on the canvas.
- **UML mode (`mode: "uml"`)**: a real UML model on the canvas — classes, interfaces, and enums with attributes and operations, relations with multiplicities, state machines, and sequence diagrams — drawn live with **TypeScript and Python code generation**.
- **Notes & Cards**: markdown stickies (notes you add are tagged `author: "user"` so the agent can read them as feedback) and structured diagram cards with collapsible subgraph groups (`create_group`) and drill-down canvases (`sub_canvas_id`).
- **Boxes**: in Board or Diagram, select **Box**, drag a rectangle and type a label. Enter saves, Shift+Enter adds a line. Double-click to edit, drag to move, or resize from the lower-right corner. Ctrl-click two boxes in order to draw an arrow. Esc exits drawing.
- **Region zoom**: Shift-drag a rectangle and release to zoom to it. Esc cancels the gesture; F fits the whole canvas.
- **Annotations**: pin comments and draw on the canvas in Annotate mode, then send the marks to the agent. **Annotate → Box** prompts for an optional label. Click a rectangle in Annotate mode to edit or remove its label.
- **Related canvases**: link peer canvases; they appear in the navigation dock with back/forward history.
- **Sessions**: scope canvases by workspace session (`--session <id>` / MCP session metadata), so concurrent agent chats never draw on each other's boards.
- **`.acanvas` bundles**: export a canvas and everything connected to it (drill-downs, child and linked canvases, shared UI state) as one zip file, and import it back as fresh canvases with remapped IDs.
- **Offline HTML**: select **Export → Offline viewer (.html)** and double-click the file in a modern browser. Explore read-only boards, diagrams, walkthroughs and UML views. HTML and Mermaid boards are embedded as PNGs.
- **Interactive exports**: files with Lua apps also include their scripts, state and WebAssembly runtime (about 16 MB extra per file). On mixed boards, select **· Apps** in the canvas menu. Controls, shared state and dock layouts work offline. Changes stay in this browser for this file where local storage is available, otherwise for this session. **Reset app** restores the exported workspace. No changes or events go back to the server or agent.
- **Folder snapshots**: save canvases to a folder as portable `.canvas.json` files and load them back without overwriting existing work.
- **Arrows** between items, **version history** for every edit, and **multiple canvases** (one per project or topic), persisted as JSON in `data/canvases/`.

Needs a Rust toolchain (2024 edition) and local Chromium/Chrome for headless HTML/Mermaid board snapshots and screenshots.
By default `canvas-server` listens on `127.0.0.1` only — it is a local tool, not a network service.

## Linux downloads

Download the desktop or WASM (WSL) `.tar.gz` from [GitHub Releases](https://github.com/elketron/agent-canvas/releases) and extract it on Linux to preserve executable permissions. For development builds, open **Actions → Build Agent Canvas**, select a successful run, and unzip the artifact first.

| Linux x86-64 artifact | Start from the extracted directory |
|---|---|
| `agent-canvas-wsl-linux-x86_64` | Run `./canvas-server` in WSL and open **http://localhost:4477** in a current Windows browser with WebGL and WebAssembly enabled. Keep the `web/` directory next to the server. |
| `agent-canvas-desktop-linux-x86_64` | Run `./canvas-ui` on a Linux desktop. It starts the server automatically. |

Both include `canvas-mcp` and `canvas-demo`. Keep `offline/` next to the desktop server for interactive HTML exports. The WSL package serves the full editor, including Lua UI mode, from the same origin as the API. Data and import/export paths are on the server; for example, `/mnt/c/Users/yourname/Downloads/example.html` saves to Windows from WSL. Install Chrome or Chromium **on the server** for HTML/Mermaid snapshots and screenshots.

### Publishing a release

Push a version tag such as `v0.1.0` to trigger **Release Agent Canvas**. It uses the same `AETHER_DEPLOY_KEY` secret as CI, runs the build and smoke tests, then publishes both archives and `SHA256SUMS` with generated release notes.

## Build & Run

The workspace expects a sibling checkout of `elketron/aether` at `../aether` for `aether-components` and `aether-lua-ui`. CI pins the revision in `.github/workflows/ci.yml` and reads it with the read-only `AETHER_DEPLOY_KEY` Actions secret.

```sh
cargo build --release
```

This builds four binaries in `target/release/`:

| binary | purpose |
|---|---|
| `canvas-server` | HTTP, SSE, and WebSocket backend server (default `http://127.0.0.1:4477`) |
| `canvas-ui` | Native egui + Lua desktop viewer (auto-starts `canvas-server` if needed) |
| `canvas-mcp` | Stdio JSON-RPC 2.0 MCP server (auto-starts `canvas-server` if needed) |
| `canvas-demo` | Seeds interactive Lua UI demo canvases on a running `canvas-server` |

To build the browser frontend, install `wasm32-unknown-unknown` with rustup, WASI SDK 34 and `wasm-bindgen-cli` 0.2.130. Set `WASI_SDK_PATH` to the SDK root and put `wasm-bindgen` on `PATH`. Then run:

```sh
scripts/build-web.sh
CANVAS_WEB_DIR="$PWD/target/web" ./target/release/canvas-server
```

`scripts/package-linux.sh` creates both archives under `target/dist/` after the native and browser builds. Run `CHROME_BIN=chromium scripts/smoke-linux.sh` to test the packaged editor. GitHub Actions runs on `main`, `feature/**`, same-repository pull requests, or **Run workflow**.

Launch the viewer (it will auto-start `canvas-server` on `127.0.0.1:4477` if not already running):

```sh
./target/release/canvas-ui
```

The standalone selector and Jump search browse all sessions. `--session <id>` or
`OPENCODE_SESSION_ID` limits them to one workspace. Opening a canvas uses its own
session for edits and live focus. Use `--canvas <id>` to open a specific canvas.

Or run the server explicitly:

```sh
./target/release/canvas-server
```

In this repository, Claude Code and OpenCode pick up `.mcp.json` / `opencode.json` automatically (pointing to `./target/release/canvas-mcp`). To register the MCP server globally for use from **any** project:

```sh
claude mcp add --scope user canvas -- ~/Projects/agent-canvas/target/release/canvas-mcp
opencode mcp add canvas --global -- ~/Projects/agent-canvas/target/release/canvas-mcp
opencode mcp list
```

Then ask, for example: *"Diagram this app's architecture on the canvas"* or *"Mock up 3 variants of the settings page on a new canvas"*.

### Demo canvases

With `canvas-server` running, seed the example Lua UI workspaces:

```sh
./target/release/canvas-demo ui        # "Canvas UI demo" (Plan builder, Approval gate, State inspector, JSON tool)
./target/release/canvas-demo incident  # "Incident INC-2026-114" (live KPIs, resources, triage checklist, notes)
./target/release/canvas-demo all       # both
```

## Canvas UI mode (Lua 5.4 boards)

Interactive `ui` boards are Lua 5.4 scripts composed with `aether-components` widgets via `aether-lua-ui`. Define `function render(ui, canvas) ... end`:

- **Layout**: `ui.column(fn)`, `ui.row(fn)`, `ui.grid(cols, fn)`, `ui.split_h(ratio, l, r)`, `ui.scroll(fn)`, `ui.card(opts, fn)`, `ui.space(px)`, `ui.divider()`
- **Text & status**: `ui.heading(t)`, `ui.section(t)`, `ui.text(t)`, `ui.muted(t)`, `ui.badge(t, tone)`, `ui.metric(label, val, opts)`, `ui.progress(frac, opts)`
- **Inputs**: `ui.button(label, opts, fn)`, `ui.input(key, opts)`, `ui.multiline(key, opts)`, `ui.checkbox(label, v, fn)`, `ui.toggle(label, v, fn)`, `ui.select(key, options, opts)`, `ui.slider(key, min, max, opts)`, `ui.tabs(key, labels)`
- **Data**: `ui.table(cols, rows, opts)`, `ui.kv(k, v)`, `ui.markdown(t)`, `ui.code(lang, s)`, `ui.sparkline(vals, opts)`, `ui.bar_chart(labels, vals, opts)`

And talk to the canvas & agent through the `canvas` bridge:

| call | what it does |
|---|---|
| `canvas.state.get()` / `.set(v)` / `.update(patch)` | persistent JSON for this board (128 KB cap, not part of version history) |
| `canvas.emit(type, payload)` | record a user action — the agent reads these with `get_ui_events` |
| `canvas.on("state", fn)` | react when the agent pushes new state with `set_ui_state` |
| `canvas.shared.get(key)` / `.all()` / `.keys()` / `.has(key)` | read the canvas's shared store |
| `canvas.shared.set(key, v)` / `.delete(key)` / `.on(key, fn)` | write and subscribe to shared canvas state |
| `canvas.notify(text)` / `canvas.set_title(t)` | show a toast in the viewer / rename the board |
| `canvas.open(id)` / `canvas.focus(node_id)` | navigate or pan to a canvas or board |
| `canvas.node`, `canvas.theme` | board metadata (`id`, `title`) and theme tokens |

### Shared state between boards

`canvas.state` belongs to one board. `canvas.shared` belongs to the canvas: a keyed JSON store that every app board on it reads and writes, and that the agent reads and writes with `get_shared_state` and `set_shared_state`.

```lua
-- filters board
canvas.shared.set("filters.region", region)

-- chart board
local region = canvas.shared.get("filters.region") or "us-east"
```

Writes get a monotonic revision from `canvas-server` so last write wins per key and late updates never roll a key back. Limits: 200 keys, 120 characters per key, 128 KB per value, 512 KB total.

Reference Lua boards live in `scripts/demo-uis/`:
`plan-builder.lua`, `approval-gate.lua`, `state-inspector.lua`, `json-tool.lua`, `incident-report.lua`, `mockup-control.lua`, and `settings-live.lua`.

## Agent MCP tools

| tool | purpose |
|---|---|
| `create_html_board` / `create_diagram` / `create_note` | draw HTML mockups, Mermaid diagrams, and markdown notes (auto-placed unless x/y given) |
| `create_card` / `create_group` | build interactive diagram node cards and collapsible subgraph containers |
| `create_ui` | create a live Lua 5.4 interactive app board (`canvas.state`, `canvas.emit`, `canvas.shared`) |
| `set_ui_state` | push JSON into a live board; the running UI updates immediately |
| `set_shared_state` / `get_shared_state` | write / read the keyed store shared by every board on a canvas |
| `get_ui_events` | read actions the user performed inside UI boards (`since`, `clear` supported) |
| `get_annotations` / `resolve_annotations` | read pinned comments and drawings from Annotate mode (optionally with a PNG of the marked area), and resolve them with a reply |
| `uml_class` / `uml_relation` / `uml_state` / `uml_transition` | build the UML model of a `mode="uml"` canvas |
| `uml_sequence` / `uml_message` / `uml_fragment` | build sequence diagrams on a UML canvas |
| `uml_remove` | remove a UML element (and its dependents) |
| `get_uml` / `uml_generate_code` | read the UML model back; generate TypeScript or Python |
| `update_node` | full replace or exact find/replace `edits`; previous content is kept as a version |
| `get_canvas` / `get_node` | read the canvas back, including user notes and `viewer.focusedNodeId` |
| `link_canvases` / `unlink_canvases` | relate two canvases as peers (symmetric) |
| `export_bundle` / `import_bundle` | export/import a canvas and its connected canvases as one `.acanvas` zip file; use `format: "html"` on export for the offline viewer |
| `save_canvases_to_folder` / `load_canvases_from_folder` | portable `.canvas.json` folder snapshots |
| `connect` / `disconnect` | arrows between items |
| `focus` | focus an item in the open viewer |
| `screenshot` | capture a canvas or single item as a PNG image block via headless Chromium |
| `list_canvases` / `create_canvas` / `set_canvas_mode` / `delete_node` | workspace housekeeping (`list_canvases` scopes to the session; `all_sessions: true` lists all) |

## Events to the agent

When the user acts in a UI board (`canvas.emit`) or sends annotations, `canvas-mcp` forwards `notifications/composer/event` over stdio with `{ session?, text, data: { canvasId, nodeId, type, payload, at } }`. Hosts that pass `params._meta["composer/session"]` receive notifications scoped to the session that owns that canvas. Hosts that ignore custom notifications still work via `get_ui_events` and `get_annotations`.

## `.acanvas` bundles & folder snapshots

An `.acanvas` file is a zip archive containing a canvas and everything connected to it (drill-down `subCanvasId` and child canvases recursively, plus linked canvases by default):

```
manifest.json               { format: "agent-canvas-bundle", version: 1, root, canvases: [{ id, name, mode, file, sharedFile? }], assets: [] }
canvases/<id>.json          one canvas: boards, arrows, layout, flows, UML, open annotations, links
canvases/<id>.shared.json   that canvas's shared UI state, when present
assets/                     reserved for board assets
```

Importing a bundle or folder snapshot (`load_canvases_from_folder`) always creates **new** canvases with fresh remapped IDs in the target workspace, preserving internal references without overwriting existing work.

## Configuration

All binaries accept CLI flags (`--help`) and environment variables:

| variable | default | purpose |
|---|---|---|
| `CANVAS_PORT` | `4477` | HTTP / SSE / WebSocket port (`canvas-server`, `canvas-mcp`, `canvas-demo`) |
| `CANVAS_HOST` | `127.0.0.1` | bind address for `canvas-server` |
| `CANVAS_DATA_DIR` | `data/canvases` | directory for `<id>.json` canvas files |
| `CANVAS_EVENTS_FILE` | `data/ui-events.json` | persisted UI event log |
| `CANVAS_CACHE_DIR` | `data/cache` | directory for `<sha256>.png` 2× DPR board snapshots |
| `CANVAS_URL` | `http://127.0.0.1:$CANVAS_PORT` | target `canvas-server` URL (disables auto-spawn in `canvas-mcp`) |
| `CANVAS_SERVER_BIN` | sibling `canvas-server` / PATH | explicit `canvas-server` binary path for auto-spawn |
| `CANVAS_CHROMIUM_PATH` | common system paths | Chromium/Chrome binary for headless board snapshots & screenshots |
| `OPENCODE_SESSION_ID` | unset | default workspace session id |

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
```

`data/` and `target/` are gitignored.

## Workspace Layout

```
crates/canvas-core    data model, file store, .acanvas bundles, folder snapshots, UML codegen, event log
crates/canvas-render  warm headless Chromium CDP renderer, 2x DPR snapshot cache, canvas screenshot compositor
crates/canvas-server  Axum HTTP/SSE/WS backend (`canvas-server`) + demo seeder (`canvas-demo`)
crates/canvas-mcp     stdio JSON-RPC 2.0 MCP server (`canvas-mcp`)
crates/canvas-ui      native egui + Lua desktop viewer (`canvas-ui`) built on aether-components & aether-lua-ui
scripts/demo-uis/     Lua 5.4 source files for the interactive demo boards
```

## License

Apache-2.0. See [LICENSE](LICENSE).
