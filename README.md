# Agent Canvas

An infinite canvas that an AI agent draws on through MCP, and that you watch and edit live in the browser.

- **HTML boards**: UI mockups, rendered live in sandboxed iframes. Tailwind or other CDN scripts work.
- **UI mode (`mode: "ui"`)**: its own dedicated non-infinite workspace mode alongside **Board**, **Diagram** and **UML**, with **dockable boards** (resizable horizontal/vertical splits, drag-to-dock drop zones, tabbed panes, maximize/restore, and a minimized dock shelf). HTML items are *live apps* with a `window.canvas` API (persistent state, events back to the agent), so each docked board can be a real settings panel, calculator, dashboard, or approval gate.
- **UML mode (`mode: "uml"`)**: a real UML model on the canvas — classes, interfaces and enums with attributes and operations, relations with multiplicities, state machines and sequence diagrams — drawn live as you or the agent build it, with **TypeScript and Python code generation**.
- **Diagrams**: Mermaid (flowcharts, sequence, ER, class, C4, architecture…).
- **Notes**: markdown stickies. Notes you add are tagged `author: "user"`, so the agent can read them as feedback.
- **Annotations**: pin comments and draw on the canvas in Annotate mode, then send the marks to the agent.
- **Related canvases**: link peer canvases with the ⧉ picker; they appear in a bottom-left dock with back/forward history.
- **Sessions**: `?session=<id>` scopes a workspace of canvases. Each agent session gets its own default canvas and its own URL, so two chats never draw on each other's boards; canvases without a session stay in the default workspace.
- **`.acanvas` bundles**: download a canvas and everything connected to it (drill-downs, child and linked canvases, shared UI state) as one file with ⤓, and open one with ⤒ or by dropping it on the page.
- **Shared UI state**: every app board on a canvas can read and write one keyed store (`canvas.shared`), so several boards work as one app.
- **Folder snapshots**: save canvases to a folder as portable `.canvas.json` files and load them back; IDs are remapped so imports never overwrite.
- **Arrows** between items, **version history** for every edit, and **multiple canvases** (one per project or topic).
- Everything is saved as JSON in `data/canvases/`.

Needs [Bun](https://bun.sh) 1.2+ (plus `playwright-core` for the `screenshot` tool).
By default the server listens on `127.0.0.1` only — it is a local tool, not a network service.

## Use it

```sh
bun install          # one dependency: playwright-core
bun start            # canvas at http://localhost:4477 (optional: the MCP server starts it on demand)
```

In this folder, Claude Code and OpenCode pick up `.mcp.json` / `opencode.json` automatically. To use the
canvas from **any** project (for example, to diagram that project's architecture):

```sh
claude mcp add --scope user canvas -- bun ~/Projects/agent-canvas/src/mcp.ts
```

Then ask, for example: *"Diagram this app's architecture on the canvas"* or *"Mock up 3 variants of the settings page on a new canvas"*.

Run `bun run demo` to seed the **“Canvas UI demo”** canvas with four interactive apps and try the loop yourself.
Run `bun run demo:incident` for a bigger example: an Azure-style incident report (Application Insights metrics,
Function App resources, triage checklist) whose acknowledge/mitigate/resolve actions change the live data and emit events.

## Canvas UI mode

Every HTML item runs real JavaScript inside a sandboxed iframe. The server injects a small runtime
(`public/canvas-runtime.js`) that gives the page a host API, bridged over `postMessage`:

| call | what it does |
|---|---|
| `canvas.state.get()` / `.set(v)` / `.update(patch)` / `.current()` | persistent JSON for this card (128 KB cap, not part of version history) |
| `canvas.emit(type, payload)` | record a user action — the agent reads these with `get_ui_events` |
| `canvas.on('state', fn)` | react when the agent pushes new state with `set_ui_state` |
| `canvas.shared.get(key)` / `.all()` / `.keys()` / `.has(key)` | read the canvas's shared store, which every app board on the canvas shares (sync) |
| `canvas.shared.set(key, v)` / `.set({k: v})` / `.update(key, fn)` / `.delete(key)` / `.replace(obj)` | write it; `null` removes a key |
| `canvas.shared.on(key \| '*', (value, {key, origin}) => …)` | react to changes by any board (`origin: "remote"`), this board (`"local"`) or the agent; returns an unsubscribe |
| `canvas.autosize()` | make the card fit the app’s content (sizes once layout is ready, then follows changes) |
| `canvas.resize({height, width})` | manual size in iframe-viewport pixels (the card adds its header) |
| `canvas.notify(text)` / `canvas.setTitle(t)` | toast in the canvas UI / rename the card |
| `canvas.open(nodeIdOrCanvasId)` / `canvas.focus(nodeId)` | navigate or pan to something |
| `canvas.theme`, `canvas.node`, `canvas.standalone` | palette tokens, `{id, title, canvasId}`, and whether it’s running standalone |

### Shared state between boards

`canvas.state` belongs to one card. `canvas.shared` belongs to the canvas: a keyed JSON store that
every app board on it reads and writes, and that the agent reads and writes with `get_shared_state`
and `set_shared_state`. A filter board can write `filters.region` and a chart board on the same
canvas redraws when it changes:

```js
// filters board
select.onchange = () => canvas.shared.set("filters.region", select.value);
// chart board
canvas.shared.on("filters.region", (region) => draw(region));
draw(canvas.shared.get("filters.region"));
```

Writes apply locally at once and reach the other boards over the event stream. Each write gets a
revision from the server, and a key only ever moves to a newer revision, so last write wins per key and
a late or reordered update never rolls a key back. Name keys by feature (`filters.region`, `selection.ids`)
so boards don't step on each other. Limits: 200 keys, 120 characters per key, 128 KB per value,
512 KB in all. A refused write throws and the board's copy goes back to the server's.

The point is the loop, not the animation: the agent draws a control, you use it, and your input comes
back as data. `↗` opens the app full-page at `/api/nodes/:id/app` — the same API works there, talking
to the server directly, so the state and event log are shared with the canvas.

Editing a card’s content reloads only that app; state, title and position changes don’t reload it.
Apps should call `canvas.autosize()` (or `canvas.resize()`) if they want their card to fit.
Double-click an app card (header or edge) to zoom it to 1:1 for comfortable use.

The four demo apps live in `scripts/demo-uis/` and are good starting points:
`plan-builder.html` (state + emit), `approval-gate.html` (a decision the agent reads),
`state-inspector.html` (persistence across reloads), `json-tool.html` (a small utility).
`incident-report.html` is the larger incident demo: live KPIs, expandable Azure resources,
a timeline, triage checklist, notes, and status actions that emit events.

## Agent tools

| tool | purpose |
|---|---|
| `create_html_board` / `create_diagram` / `create_note` | draw items (auto-placed unless x/y given) |
| `create_ui` | create an interactive app card (state, `canvas.emit`, `canvas.on('state')`) |
| `set_ui_state` | push JSON into a live app; the running UI updates immediately |
| `set_shared_state` / `get_shared_state` | write / read the keyed store every app board on a canvas shares (`canvas.shared`) |
| `get_ui_events` | read the actions the user performed inside UIs (`since`, `clear` supported) |
| `get_annotations` / `resolve_annotations` | read what the user pinned and drew in Annotate mode (optionally with a picture of the marked area), and mark it done with a reply |
| `uml_class` / `uml_relation` / `uml_state` / `uml_transition` | build the UML model of a `mode="uml"` canvas |
| `uml_sequence` / `uml_message` / `uml_fragment` | build interaction (sequence) diagrams on it |
| `uml_remove` | take out a class, relation, state, transition, sequence, message or fragment (with what depends on it) |
| `get_uml` / `uml_generate_code` | read the model back; generate TypeScript or Python from it |
| `update_node` | full replace or cheap find/replace `edits`; old content is kept as a version |
| `get_canvas` / `get_node` | read the canvas back, including your notes and which board the user has in focus (`viewer.focusedNodeId`) |
| `link_canvases` / `unlink_canvases` | relate two canvases as peers (symmetric) |
| `export_bundle` / `import_bundle` | write a canvas and everything connected to it as one `.acanvas` file; open one as new canvases |
| `save_canvases_to_folder` / `load_canvases_from_folder` | portable `.canvas.json` snapshots |
| `connect` / `disconnect` | arrows between items |
| `focus` | put an item in focus in the user's open view: zoomed to fit, everything else dimmed |
| `screenshot` | capture a canvas or single item as a PNG image block (Playwright CDP open tab → headless fallback) |
| `list_canvases` / `create_canvas` / `delete_node` | housekeeping (`list_canvases` shows the session's canvases; `all_sessions: true` shows every workspace) |

## Events to the agent, and serving behind a proxy

When the user does something in a UI card (`canvas.emit`), the MCP server also sends
`notifications/composer/event` with `{ session?, text, data: { canvasId, nodeId, type, payload, at } }`.
A host that runs several sessions (composer) names the calling session in a tool call's
`params._meta["composer/session"]`; the event names the session that last used that canvas, or no
session (the host then picks its last caller). Hosts that don't know this notification ignore it,
and `get_ui_events` keeps working either way.

The web UI only uses relative URLs, so it also works under a path prefix, e.g. composer's
`[apps.canvas] url = "http://127.0.0.1:4477"`, served at `/apps/canvas/`.

## `.acanvas` bundles

An `.acanvas` file is a zip of a canvas and the canvases that belong with it: its drill-down
(`subCanvasId`) and child canvases, recursively, and by default its related (linked) canvases too.
Exporting a sub-canvas doesn't pull in its parent. In the UI, ⤓ downloads the current canvas as a
bundle, and ⤒ opens one (so does dropping an `.acanvas` file on the page). The agent uses
`export_bundle` and `import_bundle`, and the HTTP API is `GET /api/canvases/:id/bundle[?links=0]`
and `POST /api/bundles/import` (body: the file).

```
manifest.json               { format: "agent-canvas-bundle", version: 1, root, canvases: [{ id, name, mode, file, sharedFile? }], assets: [] }
canvases/<id>.json          one canvas: boards, arrows, layout, flows, UML, open annotations, links
canvases/<id>.shared.json   that canvas's shared UI state, when it has any
assets/                     reserved for images and other files boards refer to
```

Opening a bundle always creates **new** canvases with fresh ids in the current workspace, and keeps
the references between them. Resolved annotations and the workspace a canvas came from are not
exported. Bundles are read in memory with limits on size, entry count and checksums, and entry names
are never used as paths on disk. A bundle from a newer format version is refused with a message.

## Folder snapshots

`save_canvases_to_folder` writes one `.canvas.json` per canvas (pass `canvas_ids`, or omit to save everything).
`load_canvases_from_folder` imports every `.canvas.json` in that folder as **new** canvases — canvas, node and
edge ids are remapped, so loading never overwrites existing work. Links, parent/child canvases, drill-down
sub-canvases, edges and flows are preserved when the referenced canvases are all in the folder.

Example: *“Save the repo graph and both drill-down canvases to `~/canvas-backups/repo`, then load it back with
the prefix `restored-`.”*

## UI

Drag the background to pan · Ctrl/⌘ + scroll to zoom · drag a header to move · drag the corner to resize ·
✎ edits source and restores old versions · ↗ opens the item full-page · double-click adds a note · F fits everything on screen ·
⧉ relates canvases · ← / → (or Alt+← / Alt+→) walk back and forward between them.

**Board focus** (Board mode): click a board and it takes focus — the camera glides until the board fills the view and every
other board dims. Move between boards by clicking another dimmed board (anywhere on it, even inside its app), or with
← → ↑ ↓ (nearest board in that direction), Tab / Shift+Tab (reading order) or the ‹ › buttons in the focus bar.
Esc, a click on empty canvas, or F goes back to the overview you started from. A focused board is kept in the URL as
`#node=<id>`, so a reload — or a link you paste into the tab you already have open — lands on the same board.
Dragging still moves a board, and its buttons (✎ ↗ ✕) and resize corner do not change the focus.

**Touchscreens**: one finger pans, also when it starts on a board's content, and two fingers pinch to zoom around their
midpoint. Drag a header to move a board. A live app only takes touches once its board is focused (tap it, in Board mode) or
selected (Diagram mode), so a pan that starts on an app never ends up inside it. On a screen 720px wide or less the toolbar folds
to one row (canvas, modes, live dot): ⋯ unfolds the rest, and a tap on the canvas folds it again. The minimap starts
folded there, and whether you open it is remembered separately from the desktop setting.

**Quick switcher** (⌘K / Ctrl+K, or the button next to the canvas picker): search every board on every canvas, and every canvas,
by name; ↑↓ and ↵ to jump. Picking a board on another canvas opens that canvas with the board in focus.

**Minimap** (Board and Diagram modes, bottom right): one marker per board — click a marker to focus that board, drag to move
the view, click `MAP` to fold it away (remembered). A focused board is fitted clear of it.

**Undo / redo** (⌘Z / ⇧⌘Z, Ctrl+Z / Ctrl+Y, or ↶ ↷ in the toolbar) covers your own moves, resizes and deletes — a deleted board
comes back with the same id, content, arrows and group — plus dock layout changes (dock, minimize, restore, resize, auto-tile).
It lives in the browser tab and in the server's memory: after a reload or a server restart there is nothing to undo, and
deleting a whole canvas is not undoable.

**UI mode**: clicking a docked board's content focuses its pane, like clicking its tab does.

**Annotate** (`A`, or the Annotate button; Board and Diagram modes): pin comments on a board or a spot, draw with pen, arrow
and box, add text labels. Marks are anchored to the board they start on and move with it. **Send to agent** hands the unsent
marks to your agent with an optional note — it is notified at once and can read them again later. Sent marks turn quiet;
they disappear when the agent resolves them. Click a mark to edit, delete or resolve it; ⌘Z undoes marks too.

**UML mode**: the bar at the top switches between the class diagram, each state machine and each sequence diagram. Click a
box to inspect it in the drawer, drag a class or state to rearrange it (⌘Z undoes), and press **Code** for the generated
TypeScript or Python. The agent builds the model with the `uml_*` tools and it appears as it goes.

**Sessions**: a canvas URL can carry `?session=<id>`, and the browser then shows only that session's canvases — its picker,
switcher and related list never mix workspaces. The chip next to the canvas picker shows the current session and switches
to another. A link to a canvas without the session still opens in the workspace that owns it. Agents work in the workspace
of their own session (the host's session id, else `OPENCODE_SESSION_ID`, or an explicit `session` argument), and every
"View:" URL they give you carries it.

## Configuration

All configuration is environment-based; there are no config files to edit.

| variable | default | purpose |
|---|---|---|
| `CANVAS_PORT` | `4477` | HTTP/SSE port |
| `CANVAS_HOST` | `127.0.0.1` | bind address. Set `0.0.0.0` only if you deliberately want LAN access |
| `CANVAS_DATA_DIR` | `data/canvases` | where canvas JSON files live |
| `CANVAS_EVENTS_FILE` | `data/ui-events.json` | persisted UI event log |
| `CANVAS_URL` | `http://localhost:$CANVAS_PORT` | MCP client target; set it to use an already-running server |
| `CANVAS_CDP_URL` | probes `127.0.0.1:9222/9223/9229` | Chrome DevTools endpoint for open-tab screenshots |
| `CANVAS_CHROMIUM_PATH` | common system paths | Chromium binary for headless screenshots |

## Development

```sh
bun test             # store, bundle + import/export tests (isolated temp data dir)
bun run test:e2e     # browser checks: focus, switcher, minimap, undo, diagram & dock (needs Chromium)
```

`bun run test:e2e` starts the server on a free port with a temporary data directory and drives headless Chromium through the
real UI, so it never touches your canvases. Set `CHROME_PATH` if Chromium is not in a standard location. It is opt-in and
not part of `bun test`, which stays hermetic.

`data/` is gitignored: it holds your canvases, the UI event log and `server.log`. The demo scripts seed
throwaway example canvases and are safe to run against a fresh checkout.

CI (`.github/workflows/ci.yml`) runs the test suite and boots the server for a smoke test on every push
to `main` and on pull requests.

## License

Apache-2.0. See [LICENSE](LICENSE).

## Layout

```
src/store.ts       file-backed canvas/node/edge store (incl. per-node app state)
src/events.ts      ring-buffered log of UI events (data/ui-events.json)
src/bundle.ts      .acanvas bundles: zip writer/reader, export and import
src/server.ts      REST API + SSE + static UI + runtime injection (port 4477, env CANVAS_PORT)
src/uml-codegen.ts TypeScript / Python generation from a canvas UML model
src/screenshot.ts  Playwright CDP (open tab) + headless PNG capture
src/mcp.ts         stdio MCP server → calls the HTTP API; starts server.ts in the background if needed
public/app.js      canvas UI; host side of the postMessage app bridge
public/canvas-runtime.js  the window.canvas API injected into every HTML app
scripts/           demo seeding + demo app sources
tests/             store and import/export tests
tests/e2e/         opt-in browser checks (bun run test:e2e)
```
