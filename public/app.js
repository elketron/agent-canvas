// Agent Canvas client: Board (infinite), Diagram (interactive graph), and UI (non-infinite dockable workspace) modes.
import { MERMAID_THEME } from "./mermaid-theme.js";
import * as dock from "./dock.js";

const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const parseMode = (m) => (m === "diagram" ? "diagram" : m === "ui" ? "ui" : m === "uml" ? "uml" : "board");
const modeIcon = (m) => (m === "diagram" ? "◈" : m === "ui" ? "⊞" : m === "uml" ? "◫" : "▦");

async function api(method, path, body) {
  const r = await fetch(path, {
    method,
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || r.statusText);
  return j;
}

// ---- optional libs from CDN (UI still works without them) --------------------
let marked = null;
let mermaid = null;
const libsReady = Promise.all([
  import("https://cdn.jsdelivr.net/npm/marked@15.0.7/lib/marked.esm.js")
    .then((m) => {
      marked = m.marked;
      marked.use({ renderer: { html: (t) => esc(typeof t === "string" ? t : t.text) } });
    })
    .catch((e) => console.warn("marked unavailable", e)),
  import("https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.esm.min.mjs")
    .then((m) => {
      mermaid = m.default;
      mermaid.initialize({
        startOnLoad: false,
        theme: "base",
        securityLevel: "strict",
        fontFamily: MERMAID_THEME.fontFamily,
        themeVariables: MERMAID_THEME,
      });
    })
    .catch((e) => console.warn("mermaid unavailable", e)),
]);

const md = (text) => (marked ? marked.parse(text || "") : `<p>${esc(text || "").replace(/\n/g, "<br>")}</p>`);

const COLLAPSED_H = 98;
const DOCK_TAB_H = 36;
const DOCK_GAP = 8;

// ---- state -----------------------------------------------------------------
const viewport = $("#viewport");
const world = $("#world");
const edgesSvg = $("#edges");
const dockLayer = $("#dockLayer");
const dockDrop = $("#dockDrop");
const dockPreview = $("#dockPreview");
const dockGhost = $("#dockGhost");
const dockShelf = $("#dockShelf");

const state = {
  canvasId: null,
  session: "", // workspace id from ?session=… ("" = the default workspace)
  canvas: null,
  canvases: [],
  mode: "board", // "board" | "diagram" | "ui"
  view: { x: 0, y: 0, k: 1 },
  els: new Map(), // nodeId -> { el, body, rev, node }
  selected: null,
  focused: null, // board mode: the board the camera is focused on (everything else dims)
  preFocusView: null, // camera to return to when focus is left
  press: null, // pointerdown bookkeeping { id, sx, sy, moved, focusable } to tell a click from a drag
  linking: false,
  linkFrom: null,
  flowId: null,
  flowStep: 0,
  trail: [], // [{ id, name, fromNodeId }] for drill-down breadcrumbs
  nav: [], // [{ id, name, trail, view }] canvas back/forward history
  navIndex: -1,
  z: 10,
  pan: null,
  drag: null,
  anim: null,
  flash: new Set(),
  downNode: null, // node id under the last pointerdown (pointer capture retargets dblclick)
  // UI mode (dockable workspace) state
  dockLayout: null,
  dockRects: { panes: new Map(), splitters: [] },
  dockMaximized: null,
  dockDrag: null,
  dockSplit: null,
  dockFlashPane: null,
  // annotations (board & diagram modes)
  annotating: false,
  annTool: "pin",
  annColor: "#e05a5a",
  annDraft: null, // the mark being drawn: { kind, nodeId, ox, oy, sx, sy, ex, ey, points, cx, cy, moved }
  annEditing: null, // id of the mark open in the comment dialog
  // UML mode
  umlView: null, // which diagram is showing: { kind: "classes" } | { kind: "states", classId } | { kind: "seq", id }
  umlSel: null, // selected element: { kind, id }
  umlDrag: null, // a class/state box being dragged
};

// ---- subgraph hierarchy helpers ---------------------------------------------
function nodeMap() {
  return new Map((state.canvas?.nodes ?? []).map((n) => [n.id, n]));
}

function effectiveGeom(n) {
  if (n.type === "group" && n.collapsed) {
    return { x: n.x, y: n.y, w: Math.min(n.w, 360), h: COLLAPSED_H };
  }
  return { x: n.x, y: n.y, w: n.w, h: n.h };
}

function isHiddenByCollapse(nodeId, byId = nodeMap()) {
  let cur = byId.get(nodeId);
  const seen = new Set([nodeId]);
  while (cur?.parentId && !seen.has(cur.parentId)) {
    seen.add(cur.parentId);
    const parent = byId.get(cur.parentId);
    if (!parent) break;
    if (parent.type === "group" && parent.collapsed) return true;
    cur = parent;
  }
  return false;
}

/** Walk up parentId to find the outermost collapsed ancestor (or nodeId if visible). */
function resolveEndpoint(nodeId, byId = nodeMap()) {
  let cur = byId.get(nodeId);
  if (!cur) return null;
  let resolved = nodeId;
  const seen = new Set([nodeId]);
  while (cur?.parentId && !seen.has(cur.parentId)) {
    seen.add(cur.parentId);
    const parent = byId.get(cur.parentId);
    if (!parent) break;
    if (parent.type === "group" && parent.collapsed) resolved = parent.id;
    cur = parent;
  }
  return resolved;
}

function descendantsOf(groupId) {
  const nodes = state.canvas?.nodes ?? [];
  const out = [];
  const queue = [groupId];
  const seen = new Set([groupId]);
  while (queue.length) {
    const pid = queue.shift();
    for (const n of nodes) {
      if (n.parentId === pid && !seen.has(n.id)) {
        seen.add(n.id);
        out.push(n);
        if (n.type === "group") queue.push(n.id);
      }
    }
  }
  return out;
}

function visibleNodes() {
  const byId = nodeMap();
  return (state.canvas?.nodes ?? []).filter((n) => !isHiddenByCollapse(n.id, byId));
}

// ---- view transform & smooth camera -----------------------------------------
let saveViewTimer;
function applyView() {
  if (state.mode === "ui") {
    world.style.transform = "";
    viewport.style.backgroundPosition = "";
    viewport.style.backgroundSize = "";
    return;
  }
  const { x, y, k } = state.view;
  world.style.transform = `translate(${x}px, ${y}px) scale(${k})`;
  world.style.setProperty("--k", String(k)); // pins and labels use it to stay the same size on screen
  viewport.style.backgroundPosition = `${x}px ${y}px`;
  viewport.style.backgroundSize = `${24 * k}px ${24 * k}px`;
  $("#zoomPct").textContent = `${Math.round(k * 100)}%`;
  scheduleMinimap();
  scheduleAnnotations();
  clearTimeout(saveViewTimer);
  saveViewTimer = setTimeout(() => {
    // Remember the overview, not the transient zoom of a focused board: coming back to this canvas should land on the overview.
    const view = state.focused && state.preFocusView ? state.preFocusView : state.view;
    try { localStorage.setItem(`view:${state.canvasId}`, JSON.stringify(view)); } catch {}
  }, 300);
}

function cancelAnim() {
  if (state.anim) { cancelAnimationFrame(state.anim); state.anim = null; }
}

function animateToView(target, ms = 280) {
  if (state.mode === "ui") return;
  cancelAnim();
  const start = { ...state.view };
  const t0 = performance.now();
  const step = (now) => {
    const p = Math.min(1, (now - t0) / ms);
    const e = 1 - Math.pow(1 - p, 3);
    state.view = {
      x: start.x + (target.x - start.x) * e,
      y: start.y + (target.y - start.y) * e,
      k: start.k + (target.k - start.k) * e,
    };
    applyView();
    if (p < 1) state.anim = requestAnimationFrame(step);
    else state.anim = null;
  };
  state.anim = requestAnimationFrame(step);
}

const MIN_ZOOM = 0.05, MAX_ZOOM = 4;

function zoomAt(cx, cy, factor) {
  if (state.mode === "ui") return;
  cancelAnim();
  const v = state.view;
  const k = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, v.k * factor));
  v.x = cx - (cx - v.x) * (k / v.k);
  v.y = cy - (cy - v.y) * (k / v.k);
  v.k = k;
  applyView();
}

function toWorld(clientX, clientY) {
  const { x, y, k } = state.view;
  return { x: (clientX - x) / k, y: (clientY - y) / k };
}

function visibleRect() {
  if (document.body.classList.contains("framing")) return { left: 0, top: 0, width: innerWidth, height: innerHeight };  const inspectorOpen = !$("#inspector").hidden;
  // A focused board is centred clear of the minimap, so its resize corner stays reachable.
  const rightInset = (inspectorOpen ? 390 : 0) + (state.focused && !inspectorOpen && minimapOpen() ? 224 : 0);
  // Below the toolbar and whichever bar sits under it; their real height counts, since one can wrap onto several lines.
  const bars = ["#flowbar", "#breadcrumbs", "#annotbar", "#umlbar"].map((q) => $(q)).filter((el) => el && !el.hidden);
  const topInset = Math.max(barTop() + 6, ...bars.map((el) => el.getBoundingClientRect().bottom + 12));
  const bottomInset = state.focused ? 96 : 56; // leave room for the focus bar
  return {
    left: 48,
    top: topInset,
    width: Math.max(240, innerWidth - 96 - rightInset),
    height: Math.max(200, innerHeight - topInset - bottomInset),
  };
}

function fit(nodes = state.mode === "uml" ? umlBoxes() : visibleNodes(), animate = false) {
  if (state.mode === "ui") { renderDock(); return; }
  if (state.focused) unfocusBoard({ restore: false, animate: false });
  if (!nodes.length) { state.view = { x: 60, y: 90, k: 1 }; return applyView(); }
  const boxes = nodes.map(effectiveGeom);
  const minX = Math.min(...boxes.map((b) => b.x)), minY = Math.min(...boxes.map((b) => b.y));
  const maxX = Math.max(...boxes.map((b) => b.x + b.w)), maxY = Math.max(...boxes.map((b) => b.y + b.h));
  const box = visibleRect();
  const k = Math.min(1.08, box.width / Math.max(1, maxX - minX), box.height / Math.max(1, maxY - minY));
  const target = {
    k,
    x: box.left + (box.width - (maxX - minX) * k) / 2 - minX * k,
    y: box.top + (box.height - (maxY - minY) * k) / 2 - minY * k,
  };
  if (animate) animateToView(target);
  else { cancelAnim(); state.view = target; applyView(); }
}

function panToNode(id, { zoom } = {}) {
  if (state.mode === "ui") { focusDockNode(id); return; }
  const n = state.canvas?.nodes.find((x) => x.id === id);
  if (!n) return;
  const g = effectiveGeom(n);
  const box = visibleRect();
  const k = zoom ?? Math.max(0.75, Math.min(1.15, state.view.k));
  const cx = g.x + g.w / 2, cy = g.y + g.h / 2;
  animateToView({
    k,
    x: box.left + box.width / 2 - cx * k,
    y: box.top + box.height / 2 - cy * k,
  });
}

// ---- board focus: click a board to zoom to it, dim the rest, click another to hop ----
const FOCUS_MAX_K = 1.4;

function focusViewFor(n) {
  const g = effectiveGeom(n);
  const box = visibleRect();
  // Keep a margin so neighbouring boards stay visible (and clickable) around the focused one.
  const availW = Math.max(160, box.width * 0.8), availH = Math.max(160, box.height * 0.8);
  const k = Math.min(FOCUS_MAX_K, availW / Math.max(1, g.w), availH / Math.max(1, g.h));
  return {
    k,
    x: box.left + box.width / 2 - (g.x + g.w / 2) * k,
    y: box.top + box.height / 2 - (g.y + g.h / 2) * k,
  };
}

function focusBoard(id, { animate = true } = {}) {
  if (state.mode !== "board") return false;
  const n = state.canvas?.nodes.find((x) => x.id === id);
  if (!n || isHiddenByCollapse(id)) return false;
  if (!state.focused) state.preFocusView = { ...state.view };
  state.focused = id;
  select(id);
  const target = focusViewFor(n);
  if (animate) animateToView(target, 320);
  else { cancelAnim(); state.view = target; applyView(); }
  applyGraphHighlight();
  renderFocusBar();
  syncFocusHash();
  reportViewerFocus();
  return true;
}

function unfocusBoard({ restore = true, animate = true } = {}) {
  if (!state.focused) return;
  state.focused = null;
  const prev = state.preFocusView;
  state.preFocusView = null;
  if (restore && prev) {
    if (animate) animateToView(prev, 300);
    else { cancelAnim(); state.view = prev; applyView(); }
  }
  applyGraphHighlight();
  renderFocusBar();
  syncFocusHash();
  reportViewerFocus();
}

/** Boards in reading order: rows top to bottom, left to right within a row. */
function readingOrder() {
  const rows = [];
  for (const n of visibleNodes().slice().sort((a, b) => a.y - b.y || a.x - b.x)) {
    const cy = n.y + n.h / 2;
    let row = rows.find((r) => cy >= r.top && cy <= r.bottom);
    if (!row) { row = { top: n.y, bottom: n.y + n.h, items: [] }; rows.push(row); }
    row.top = Math.min(row.top, n.y);
    row.bottom = Math.max(row.bottom, n.y + n.h);
    row.items.push(n);
  }
  for (const r of rows) r.items.sort((a, b) => a.x - b.x);
  return rows.flatMap((r) => r.items);
}

/** Move focus to the nearest board in a direction (arrow keys); with nothing focused, to the one nearest the view centre. */
function hopFocus(dir) {
  const nodes = visibleNodes();
  if (!nodes.length) return;
  const cur = nodes.find((n) => n.id === state.focused);
  if (!cur) {
    const c = toWorld(innerWidth / 2, innerHeight / 2);
    let best = null, bestD = Infinity;
    for (const n of nodes) {
      const d = Math.hypot(n.x + n.w / 2 - c.x, n.y + n.h / 2 - c.y);
      if (d < bestD) { bestD = d; best = n; }
    }
    if (best) focusBoard(best.id);
    return;
  }
  const cx = cur.x + cur.w / 2, cy = cur.y + cur.h / 2;
  let best = null, bestScore = Infinity;
  for (const n of nodes) {
    if (n.id === cur.id) continue;
    const dx = n.x + n.w / 2 - cx, dy = n.y + n.h / 2 - cy;
    const along = dir === "left" ? -dx : dir === "right" ? dx : dir === "up" ? -dy : dy;
    if (along <= 1) continue; // not in that direction
    const across = dir === "left" || dir === "right" ? Math.abs(dy) : Math.abs(dx);
    const score = along + across * 2.5; // prefer boards that line up
    if (score < bestScore) { bestScore = score; best = n; }
  }
  if (best) focusBoard(best.id);
}

/** Move focus to the previous/next board in reading order (Tab / Shift+Tab, the focus bar arrows). */
function hopReading(delta) {
  const order = readingOrder();
  if (!order.length) return;
  const idx = order.findIndex((n) => n.id === state.focused);
  const next = idx < 0 ? (delta > 0 ? 0 : order.length - 1) : (idx + delta + order.length) % order.length;
  focusBoard(order[next].id);
}

function renderFocusBar() {
  const bar = $("#focusbar");
  const on = state.mode === "board" && Boolean(state.focused);
  document.body.classList.toggle("has-focus", on);
  const order = on ? readingOrder() : [];
  const idx = order.findIndex((n) => n.id === state.focused);
  if (!on || idx < 0) { bar.hidden = true; renderHint(); return; }
  bar.hidden = false;
  $("#focusTitle").textContent = order[idx].title;
  $("#focusCount").textContent = `${idx + 1}/${order.length}`;
  $("#focusPrev").disabled = $("#focusNext").disabled = order.length < 2;
  renderHint();
}

function renderHint() {
  $("#hint").textContent = state.mode === "diagram"
    ? "Click a layered node to enter its subgraph · Alt+Click or ⓘ to inspect · Backspace to go up · L to link · F to fit"
    : state.mode === "uml"
      ? "Click a box to inspect · drag to move it · tabs switch diagram · F to fit"
      : state.focused
        ? "← → or Tab hop between boards · drag to pan · Esc for the overview"
        : "Click a board to focus it · click another to hop · drag to pan · Ctrl/⌘ + scroll to zoom";
}

/** Keep #node=<id> in the URL while focused, so a reload (or a shared link) lands on the same board. */
function syncFocusHash() {
  const url = new URL(location.href);
  if (state.focused) url.hash = `node=${encodeURIComponent(state.focused)}`;
  else if (url.hash.includes("node=")) url.hash = "";
  else return;
  history.replaceState(null, "", url);
}

/** Tell the server what the user is looking at, so the agent's get_canvas can report it (viewer.focusedNodeId). */
let reportViewTimer;
function reportViewerFocus() {
  if (!state.canvasId) return;
  const canvasId = state.canvasId;
  const nodeId = state.mode === "board" ? state.focused : state.selected;
  clearTimeout(reportViewTimer);
  reportViewTimer = setTimeout(() => {
    api("POST", `api/canvases/${encodeURIComponent(canvasId)}/view`, { nodeId: nodeId ?? null }).catch(() => {});
  }, 150);
}

// ---- mode, breadcrumbs & graph highlight ------------------------------------
function syncModeChrome() {
  document.body.classList.toggle("mode-diagram", state.mode === "diagram");
  document.body.classList.toggle("mode-ui", state.mode === "ui");
  document.body.classList.toggle("mode-board", state.mode === "board");
  document.body.classList.toggle("mode-uml", state.mode === "uml");
  dockLayer.hidden = state.mode !== "ui";
  if (state.mode !== "board") { state.focused = null; state.preFocusView = null; }
  if (state.mode !== "ui") {
    dockShelf.hidden = true;
    dockDrop.hidden = true;
    state.dockMaximized = null;
    for (const rec of state.els.values()) rec.el.classList.remove("dock-hidden");
  } else {
    cancelAnim();
    setLinking(false);
  }
  document.querySelectorAll("[data-mode]").forEach((b) => {
    b.classList.toggle("active", b.dataset.mode === state.mode);
  });
  applyView();
  renderBreadcrumbs();
  renderFlowBar();
  renderInspector();
  applyGraphHighlight();
  renderHint();
}

async function setMode(mode, persist = true) {
  if (mode !== "board" && mode !== "diagram" && mode !== "ui") return;
  const prev = state.mode;
  state.mode = mode;
  if (mode !== "diagram") {
    state.flowId = null;
    state.flowStep = 0;
  }
  if (mode === "ui" && state.canvas) {
    state.dockLayout = dock.normalizeLayout(state.dockLayout ?? state.canvas.layout, state.canvas.nodes);
  }
  syncModeChrome();
  if (state.canvas) {
    render();
    if (prev === "ui" && mode !== "ui") {
      let saved = null;
      try { saved = JSON.parse(localStorage.getItem(`view:${state.canvasId}`)); } catch {}
      if (saved) { state.view = saved; applyView(); }
      else fit();
    }
  }
  if (persist && state.canvasId) {
    try {
      await api("PATCH", `api/canvases/${encodeURIComponent(state.canvasId)}`, { mode });
    } catch {}
  }
}

function setLinking(on) {
  state.linking = on;
  state.linkFrom = null;
  document.body.classList.toggle("linking", on);
  $("#linkMode").classList.toggle("active", on);
  for (const rec of state.els.values()) rec.el.classList.remove("link-source");
  if (on) toast("Link mode: click a source node, then a target node (or click an arrow to delete it).");
}

function buildTrail() {
  if (state.trail.length) return [...state.trail];
  // Reconstruct full ancestor chain from parentCanvasId if opened directly
  const out = [];
  const byId = new Map(state.canvases.map((c) => [c.id, c]));
  let pid = state.canvas?.parentCanvasId;
  const seen = new Set([state.canvasId]);
  while (pid && !seen.has(pid)) {
    seen.add(pid);
    const p = byId.get(pid);
    out.unshift({ id: pid, name: p?.name ?? pid });
    pid = p?.parentCanvasId;
  }
  return out;
}

function renderBreadcrumbs() {
  const el = $("#breadcrumbs");
  if (!state.canvas) { el.hidden = true; return; }
  const items = buildTrail();
  if (!items.length) { el.hidden = true; return; }
  el.hidden = false;
  el.innerHTML = items.map((item, idx) =>
    `<button class="crumb" data-crumb="${idx}">${idx === 0 ? "◈ " : ""}${esc(item.name)}</button><span class="crumb-sep">›</span>`
  ).join("") + `<span class="crumb-cur">${esc(state.canvas.name)}</span>`;
  el.querySelectorAll("[data-crumb]").forEach((b) => {
    b.onclick = () => {
      const idx = +b.dataset.crumb;
      const target = items[idx];
      loadCanvas(target.id, { focus: target.fromNodeId, keepTrail: true, entering: true, trail: items.slice(0, idx) });
    };
  });
}

function navigateUp() {
  const items = buildTrail();
  if (!items.length) return false;
  const parent = items[items.length - 1];
  loadCanvas(parent.id, { focus: parent.fromNodeId, keepTrail: true, entering: true, trail: items.slice(0, -1) });
  return true;
}

async function openSubCanvas(subCanvasId, fromNodeId) {
  if (!subCanvasId) return;
  const existing = buildTrail();
  const trail = [...existing, { id: state.canvasId, name: state.canvas?.name || state.canvasId, fromNodeId }];
  await loadCanvas(subCanvasId, { keepTrail: true, entering: true, trail });
}

// ---- lateral canvas links (persisted on the canvas; symmetric) ------------
function linkedIds() {
  if (!state.canvas) return [];
  return (Array.isArray(state.canvas.links) ? state.canvas.links : []).filter((id) => id !== state.canvasId);
}

async function toggleLink(b) {
  const a = state.canvasId;
  if (!a || !b || a === b) return false;
  const on = !linkedIds().includes(b);
  try {
    const res = await api(
      on ? "POST" : "DELETE",
      `api/canvases/${encodeURIComponent(a)}/links${on ? "" : "/" + encodeURIComponent(b)}`,
      on ? { to: b } : undefined,
    );
    state.canvas.links = Array.isArray(res?.canvas?.links) ? res.canvas.links : [];
    const entry = state.canvases.find((c) => c.id === a);
    if (entry) entry.links = [...state.canvas.links];
    return on;
  } catch (e) {
    toast(`Could not update link: ${e.message}`);
    return !on;
  }
}

function renderRelated() {
  if (!state.canvasId) return;
  const items = linkedIds()
    .map((id) => state.canvases.find((c) => c.id === id))
    .filter(Boolean)
    .sort((a, b) => a.name.localeCompare(b.name));
  const pills = $("#relatedPills");
  pills.innerHTML = items.map((c) =>
    `<button class="related-pill" data-open="${esc(c.id)}" title="${esc(c.name)}">` +
    `<span class="mode">${modeIcon(c.mode)}</span>` +
    `<span class="rname">${esc(c.name)}</span><span class="count">${c.nodes ?? 0}</span></button>`
  ).join("");
  pills.querySelectorAll("[data-open]").forEach((b) => {
    b.onclick = () => {
      if ($("#relatedDlg").open) $("#relatedDlg").close();
      loadCanvas(b.dataset.open);
    };
  });
  $("#relatedGroup").hidden = items.length === 0;
  updateDock();
}

function renderLinkDialog() {
  if (!state.canvasId) return;
  const q = $("#rdSearch").value.trim().toLowerCase();
  const linked = new Set(linkedIds());
  const list = state.canvases
    .filter((c) => c.id !== state.canvasId && (!q || c.name.toLowerCase().includes(q)))
    .sort((a, b) => a.name.localeCompare(b.name));
  const el = $("#rdList");
  el.innerHTML = list.length
    ? list.map((c) => {
        const on = linked.has(c.id);
        return `<button class="rd-row${on ? " on" : ""}" data-toggle="${esc(c.id)}">` +
          `<span class="tick">${on ? "✓" : ""}</span>` +
          `<span class="rd-name">${esc(c.name)}${c.parentCanvasId ? `<span class="sub">subgraph</span>` : ""}</span>` +
          `<span class="rd-meta">${modeIcon(c.mode)} ${c.nodes ?? 0}</span></button>`;
      }).join("")
    : `<div class="rd-empty">${q ? `No canvases match “${esc(q)}”.` : "No other canvases yet."}</div>`;
  el.querySelectorAll("[data-toggle]").forEach((b) => {
    b.onclick = async () => {
      b.disabled = true;
      await toggleLink(b.dataset.toggle);
      renderLinkDialog();
      renderRelated();
    };
  });
  $("#rdCount").textContent = `${linked.size} linked`;
}

function openRelatedDialog() {
  if (!state.canvasId) return;
  $("#rdSearch").value = "";
  renderLinkDialog();
  $("#relatedDlg").showModal();
  $("#rdSearch").focus();
}

/** Promote links created by the browser-local prototype into the persisted store. */
async function migrateLocalLinks() {
  let map = null;
  try { map = JSON.parse(localStorage.getItem("canvas-links:v1")); } catch {}
  if (!map || typeof map !== "object") return;
  const pairs = new Set();
  for (const [a, arr] of Object.entries(map)) {
    if (!Array.isArray(arr)) continue;
    for (const b of arr) {
      if (typeof b !== "string" || !b || a === b) continue;
      pairs.add([a, b].sort().join("\u0000"));
    }
  }
  localStorage.removeItem("canvas-links:v1");
  if (!pairs.size) return;
  for (const pair of pairs) {
    const [a, b] = pair.split("\u0000");
    try { await api("POST", `api/canvases/${encodeURIComponent(a)}/links`, { to: b }); } catch {}
  }
  await loadList();
  renderRelated();
  if ($("#relatedDlg").open) renderLinkDialog();
}

// ---- canvas back/forward history ------------------------------------------
function syncNavEntry() {
  const entry = state.nav[state.navIndex];
  if (!entry || !state.canvasId || entry.id !== state.canvasId) return;
  entry.name = state.canvas?.name || entry.name;
  entry.trail = state.trail.map((t) => ({ ...t }));
  entry.view = { ...state.view };
}

function pushNavEntry(entry) {
  if (state.navIndex < state.nav.length - 1) state.nav = state.nav.slice(0, state.navIndex + 1);
  state.nav.push(entry);
  if (state.nav.length > 50) state.nav.shift();
  state.navIndex = state.nav.length - 1;
  renderNav();
}

function updateDock() {
  const wasHidden = $("#navdock").hidden;
  $("#navdock").hidden = $("#historyGroup").hidden && $("#relatedGroup").hidden;
  if (state.mode === "ui" && wasHidden !== $("#navdock").hidden) renderDock();
}

function renderNav() {
  const back = $("#navBack");
  const fwd = $("#navFwd");
  if (!back || !fwd) return;
  back.disabled = state.navIndex <= 0;
  fwd.disabled = state.navIndex >= state.nav.length - 1;
  $("#historyGroup").hidden = state.nav.length <= 1;
  updateDock();
}

async function goNav(delta) {
  const next = state.navIndex + delta;
  if (next < 0 || next >= state.nav.length) return;
  if (!state.canvases.some((c) => c.id === state.nav[next].id)) {
    state.nav.splice(next, 1);
    if (next <= state.navIndex) state.navIndex = Math.max(0, state.navIndex - 1);
    renderNav();
    return goNav(delta);
  }
  syncNavEntry();
  const entry = state.nav[next];
  state.navIndex = next;
  state.trail = entry.trail.map((t) => ({ ...t }));
  await loadCanvas(entry.id, { keepTrail: true, entering: true, fromHistory: true, restoreView: entry.view });
}

async function createSubgraphForNode(nodeId) {
  const n = nodeMap().get(nodeId);
  if (!n) return;
  const sub = await api("POST", "api/canvases", {
    name: n.title,
    mode: "diagram",
    parentCanvasId: state.canvasId,
    session: state.session || undefined,
  });
  await api("PATCH", `api/nodes/${encodeURIComponent(nodeId)}`, { subCanvasId: sub.id });
  await openSubCanvas(sub.id, nodeId);
}

function activeFlow() {
  if (!state.flowId || !state.canvas?.flows?.length) return null;
  return state.canvas.flows.find((f) => f.id === state.flowId) ?? null;
}

function getHighlightSet() {
  const byId = nodeMap();
  const edges = state.canvas?.edges ?? [];
  const hotEdges = new Set();
  const hotNodes = new Set();

  if (state.mode !== "diagram") {
    if (state.mode === "board" && state.focused && byId.has(state.focused)) {
      // Board focus: the focused board stays lit, its arrows stay visible, everything else dims.
      hotNodes.add(state.focused);
      for (const e of edges) {
        if (resolveEndpoint(e.from, byId) === state.focused || resolveEndpoint(e.to, byId) === state.focused) hotEdges.add(e.id);
      }
      return { active: true, hotEdges, hotNodes };
    }
    return { active: false, hotEdges, hotNodes };
  }

  const flow = activeFlow();
  if (flow && flow.steps.length) {
    const step = flow.steps[state.flowStep] ?? flow.steps[0];
    const targetId = resolveEndpoint(step.nodeId, byId);
    if (targetId) hotNodes.add(targetId);
    if (step.edges?.length) {
      for (const eid of step.edges) {
        hotEdges.add(eid);
        const e = edges.find((x) => x.id === eid);
        if (e) {
          const a = resolveEndpoint(e.from, byId), b = resolveEndpoint(e.to, byId);
          if (a) hotNodes.add(a);
          if (b) hotNodes.add(b);
        }
      }
    } else if (state.flowStep > 0) {
      const prevId = resolveEndpoint(flow.steps[state.flowStep - 1].nodeId, byId);
      for (const e of edges) {
        const a = resolveEndpoint(e.from, byId), b = resolveEndpoint(e.to, byId);
        if ((a === prevId && b === targetId) || (b === prevId && a === targetId)) {
          hotEdges.add(e.id);
          if (a) hotNodes.add(a);
          if (b) hotNodes.add(b);
        }
      }
    } else {
      for (const e of edges) {
        const a = resolveEndpoint(e.from, byId), b = resolveEndpoint(e.to, byId);
        if (a === targetId || b === targetId) {
          hotEdges.add(e.id);
          if (a) hotNodes.add(a);
          if (b) hotNodes.add(b);
        }
      }
    }
    return { active: true, hotEdges, hotNodes };
  }

  if (state.selected) {
    const sel = byId.get(state.selected);
    const memberIds = new Set([state.selected]);
    if (sel?.type === "group") {
      for (const d of descendantsOf(sel.id)) memberIds.add(d.id);
    }
    for (const id of memberIds) hotNodes.add(id);
    // Keep containing parent group(s) undimmed when a child is selected
    let p = sel?.parentId;
    while (p && byId.has(p)) { hotNodes.add(p); p = byId.get(p).parentId; }

    for (const e of edges) {
      const a = resolveEndpoint(e.from, byId), b = resolveEndpoint(e.to, byId);
      if (!a || !b || a === b) continue;
      if (memberIds.has(e.from) || memberIds.has(e.to) || a === state.selected || b === state.selected) {
        hotEdges.add(e.id);
        hotNodes.add(a);
        hotNodes.add(b);
      }
    }
    return { active: true, hotEdges, hotNodes };
  }

  return { active: false, hotEdges, hotNodes };
}

function applyGraphHighlight() {
  const { active, hotEdges, hotNodes } = getHighlightSet();
  for (const [id, rec] of state.els) {
    const isSel = id === state.selected;
    const isHot = hotNodes.has(id);
    rec.el.classList.toggle("selected", isSel);
    rec.el.classList.toggle("focused", state.mode === "board" && id === state.focused);
    rec.el.classList.toggle("neighbor", active && isHot && !isSel && rec.node.type !== "group");
    rec.el.classList.toggle("dim", active && !isHot);
    rec.el.classList.toggle("link-source", state.linkFrom === id);
  }
  drawEdges(active, hotEdges);
  scheduleMinimap();
}

// ---- rendering ---------------------------------------------------------------
function createNodeEl(n) {
  const el = document.createElement("div");
  el.className = `node node-${n.type}${n.author === "user" ? " by-user" : ""}`;
  el.dataset.id = n.id;
  if (n.type === "group") {
    el.innerHTML = `
      <div class="head">
        <button class="group-toggle" data-act="collapse" title="Collapse / expand subgraph">▾</button>
        <span class="badge">subgraph</span>
        <span class="title"></span>
        <span class="group-drill"></span>
        <span class="group-count"></span>
        <div class="acts">
          <button data-act="edit" title="Edit subgraph">✎</button>
          <button data-act="del" title="Delete subgraph (keeps children)">✕</button>
        </div>
      </div>
      <div class="body"></div>
      <div class="resize"></div>`;
  } else {
    el.innerHTML = `
      <div class="head">
        <span class="badge">${esc(n.type === "card" ? (n.group || "node") : n.type)}</span>
        <span class="title"></span>
        <span class="nid" title="Item id (tell your agent)">${n.id}</span>
        <div class="acts">
          ${n.type === "card" ? `<button data-act="inspect" title="Inspect details without entering subgraph">ⓘ</button>` : ""}
          <button data-act="edit" title="Edit source / history">✎</button>
          <button data-act="open" title="Open in new tab">↗</button>
          <button data-act="del" title="Delete">✕</button>
        </div>
      </div>
      <div class="body"></div>
      <div class="resize"></div>`;
  }
  world.appendChild(el);
  return { el, body: el.querySelector(".body"), sig: null, node: n };
}

let mermaidSeq = 0;
async function renderMermaid(rec, n) {
  const sig = rec.sig;
  if (!mermaid) { rec.body.innerHTML = `<pre class="src">${esc(n.content)}</pre>`; return; }
  const id = `mmd-${++mermaidSeq}`;
  try {
    const { svg } = await mermaid.render(id, n.content);
    if (rec.sig !== sig) return;
    rec.body.innerHTML = svg;
    const s = rec.body.querySelector("svg");
    s?.removeAttribute("width");
    s?.removeAttribute("height");
  } catch (e) {
    document.getElementById(id)?.remove();
    document.getElementById(`d${id}`)?.remove();
    if (rec.sig !== sig) return;
    rec.body.innerHTML = `<div><div class="err">Mermaid error: ${esc(e.message ?? e)}</div><pre class="src">${esc(n.content)}</pre></div>`;
  }
}

function degreeOf(nodeId) {
  const byId = nodeMap();
  const edges = state.canvas?.edges ?? [];
  let incoming = 0, outgoing = 0;
  for (const e of edges) {
    const a = resolveEndpoint(e.from, byId), b = resolveEndpoint(e.to, byId);
    if (!a || !b || a === b) continue;
    if (b === nodeId) incoming++;
    if (a === nodeId) outgoing++;
  }
  return { incoming, outgoing };
}

function renderCardBody(rec, n) {
  const { incoming, outgoing } = degreeOf(n.id);
  const accent = n.color || "#8a82cc";
  rec.el.style.setProperty("--card-accent", accent);
  rec.el.classList.toggle("has-subgraph", Boolean(n.subCanvasId));
  const badge = rec.el.querySelector(".head .badge");
  badge.textContent = n.group || "node";
  badge.style.color = accent;
  badge.style.background = `${accent}20`;
  const subInfo = n.subCanvasId ? state.canvases.find((c) => c.id === n.subCanvasId) : null;
  const subLabel = subInfo ? `◈ ${subInfo.nodes} ${subInfo.nodes === 1 ? "node" : "nodes"} ›` : "◈ Subgraph ›";
  rec.body.innerHTML = `
    <div class="card-sub">${esc(n.subtitle || n.content.split("\n")[0] || "")}</div>
    <div class="card-foot">
      <span>${esc(n.meta || n.id)}</span>
      <span class="card-deg">
        ${n.subCanvasId ? `<span class="subgraph-pill" title="Click node to enter subgraph">${subLabel}</span>` : ""}
        ${incoming ? `<span title="Incoming edges">← ${incoming}</span>` : ""}
        ${outgoing ? `<span title="Outgoing edges">→ ${outgoing}</span>` : ""}
      </span>
    </div>`;
}

function renderGroupBody(rec, n) {
  const accent = n.color || "#8a82cc";
  rec.el.style.setProperty("--group-accent", accent);
  rec.el.classList.toggle("collapsed", Boolean(n.collapsed));
  const toggle = rec.el.querySelector(".group-toggle");
  if (toggle) toggle.textContent = n.collapsed ? "▸" : "▾";
  const badge = rec.el.querySelector(".head .badge");
  badge.textContent = n.group || "subgraph";
  badge.style.color = accent;
  badge.style.background = `${accent}22`;
  const members = descendantsOf(n.id);
  const countEl = rec.el.querySelector(".group-count");
  if (countEl) countEl.textContent = `${members.length} ${members.length === 1 ? "node" : "nodes"}`;
  const drillSlot = rec.el.querySelector(".group-drill");
  if (drillSlot) {
    drillSlot.innerHTML = n.subCanvasId
      ? `<button class="drill-btn" data-drill="${esc(n.subCanvasId)}" title="Open deeper subgraph">⤵ Dive in</button>`
      : "";
  }
  const { incoming, outgoing } = degreeOf(n.id);
  if (n.collapsed) {
    rec.body.innerHTML = `
      <span class="group-sub">${esc(n.subtitle || `${members.length} collapsed items`)}</span>
      <span class="card-deg">
        ${incoming ? `<span>← ${incoming}</span>` : ""}
        ${outgoing ? `<span>→ ${outgoing}</span>` : ""}
      </span>`;
  } else {
    rec.body.innerHTML = n.subtitle ? `<span class="group-sub">${esc(n.subtitle)}</span>` : "";
  }
}

function fillBody(rec, n) {
  rec.body.innerHTML = "";
  if (n.type === "html") {
    const f = document.createElement("iframe");
    f.setAttribute("sandbox", "allow-scripts allow-forms allow-popups allow-modals");
    f.setAttribute("title", n.title);
    // The server composes the app page: node HTML + the canvas runtime it talks to.
    f.src = `api/nodes/${encodeURIComponent(n.id)}/app?v=${n.rev}`;
    rec.body.appendChild(f);
  } else if (n.type === "diagram") {
    renderMermaid(rec, n);
  } else if (n.type === "card") {
    renderCardBody(rec, n);
  } else if (n.type === "group") {
    renderGroupBody(rec, n);
  } else {
    rec.body.innerHTML = md(n.content);
  }
}

function place(el, n) {
  const g = effectiveGeom(n);
  el.style.left = `${g.x}px`;
  el.style.top = `${g.y}px`;
  el.style.width = `${g.w}px`;
  el.style.height = `${g.h}px`;
}

function render() {
  const c = state.canvas;
  const byId = nodeMap();
  const seen = new Set();
  for (const n of c.nodes) {
    seen.add(n.id);
    let rec = state.els.get(n.id);
    if (!rec) { rec = createNodeEl(n); state.els.set(n.id, rec); }
    if (state.drag?.id === n.id) Object.assign(n, state.drag.geom);
    rec.node = n;
    const sig = `${n.type}\u0001${n.content}`;
    if (rec.sig !== sig) { rec.sig = sig; fillBody(rec, n); }
    else if (n.type === "card") { renderCardBody(rec, n); }
    else if (n.type === "group") { renderGroupBody(rec, n); }
    rec.el.querySelector(".title").textContent = n.title;
    if (state.mode !== "ui") {
      rec.el.classList.remove("dock-hidden");
      rec.el.hidden = isHiddenByCollapse(n.id, byId);
      place(rec.el, n);
      if (state.flash.has(n.id)) {
        state.flash.delete(n.id);
        rec.el.classList.remove("flash");
        void rec.el.offsetWidth;
        rec.el.classList.add("flash");
      }
    } else if (state.flash.has(n.id)) {
      state.flash.delete(n.id);
      const pane = dock.findPaneOfNode(state.dockLayout?.root, n.id);
      if (pane) state.dockFlashPane = pane.id;
    }
  }
  for (const [id, rec] of state.els) if (!seen.has(id)) { rec.el.remove(); state.els.delete(id); }
  if (state.selected && (!seen.has(state.selected) || (state.mode !== "ui" && isHiddenByCollapse(state.selected, byId)))) {
    state.selected = null;
  }
  if (state.focused && (state.mode !== "board" || !seen.has(state.focused) || isHiddenByCollapse(state.focused, byId))) {
    state.focused = null;
    state.preFocusView = null;
  }
  renderBreadcrumbs();
  if (state.mode === "ui") {
    state.dockLayout = dock.normalizeLayout(state.dockLayout ?? c.layout, c.nodes);
    renderDock();
  } else {
    applyGraphHighlight();
    renderFlowBar();
    renderInspector();
    renderFocusBar();
    scheduleMinimap();
  }
  $("#empty").hidden = c.nodes.length > 0 || state.mode === "uml";
  renderAnnotations();
  renderUml();
}

function borderPoint(a, b, curveBias = 0) {
  const ax = a.x + a.w / 2, ay = a.y + a.h / 2;
  const bx = b.x + b.w / 2, by = b.y + b.h / 2;
  let dx = bx - ax, dy = by - ay;
  if (!dx && !dy) return { x: ax, y: ay };
  if (curveBias) {
    const len = Math.hypot(dx, dy) || 1;
    dx += (-dy / len) * curveBias;
    dy += (dx / len) * curveBias;
  }
  const t = Math.min(dx ? a.w / 2 / Math.abs(dx) : Infinity, dy ? a.h / 2 / Math.abs(dy) : Infinity);
  return { x: ax + dx * t, y: ay + dy * t };
}

function drawEdges(highlightActive = false, hotEdges = new Set()) {
  if (!state.canvas) return;
  const byId = nodeMap();

  // Resolve visible endpoints (rerouting edges cleanly when a subgraph is collapsed)
  const resolved = [];
  const seenCollapsed = new Map(); // dedupe identical collapsed cross-edges
  for (const e of state.canvas.edges) {
    const fromId = resolveEndpoint(e.from, byId);
    const toId = resolveEndpoint(e.to, byId);
    if (!fromId || !toId || fromId === toId) continue;
    const isRerouted = fromId !== e.from || toId !== e.to;
    if (isRerouted) {
      const k = `${fromId}->${toId}`;
      const prev = seenCollapsed.get(k);
      if (prev) {
        if (e.label && !prev.labels.includes(e.label)) prev.labels.push(e.label);
        if (hotEdges.has(e.id)) prev.hot = true;
        continue;
      }
      const item = { id: e.id, fromId, toId, labels: e.label ? [e.label] : [], hot: hotEdges.has(e.id) };
      seenCollapsed.set(k, item);
      resolved.push(item);
    } else {
      resolved.push({ id: e.id, fromId, toId, labels: e.label ? [e.label] : [], hot: hotEdges.has(e.id) });
    }
  }

  const pairGroups = new Map();
  for (const r of resolved) {
    const key = r.fromId < r.toId ? `${r.fromId}|${r.toId}` : `${r.toId}|${r.fromId}`;
    if (!pairGroups.has(key)) pairGroups.set(key, []);
    pairGroups.get(key).push(r);
  }

  let s = `<defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path class="arrowhead" d="M0,0 L10,5 L0,10 z"/>
    </marker>
    <marker id="arrow-hot" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path class="arrowhead hot" d="M0,0 L10,5 L0,10 z"/>
    </marker>
  </defs>`;

  for (const r of resolved) {
    const a = effectiveGeom(byId.get(r.fromId));
    const b = effectiveGeom(byId.get(r.toId));
    const key = r.fromId < r.toId ? `${r.fromId}|${r.toId}` : `${r.toId}|${r.fromId}`;
    const siblings = pairGroups.get(key);
    const idx = siblings.indexOf(r);
    const dirSign = r.fromId < r.toId ? 1 : -1;
    const curve = siblings.length > 1 ? ((idx - (siblings.length - 1) / 2) * 56) * dirSign : 0;

    const p = borderPoint(a, b, curve * 0.35);
    const q = borderPoint(b, a, -curve * 0.35);
    const mx = (p.x + q.x) / 2, my = (p.y + q.y) / 2;
    const vx = q.x - p.x, vy = q.y - p.y;
    const len = Math.hypot(vx, vy) || 1;
    const nx = -vy / len, ny = vx / len;
    const cx = mx + nx * curve, cy = my + ny * curve;
    const lx = curve ? (p.x + 2 * cx + q.x) / 4 : mx;
    const ly = curve ? (p.y + 2 * cy + q.y) / 4 : my;

    const d = curve ? `M${p.x},${p.y} Q${cx},${cy} ${q.x},${q.y}` : `M${p.x},${p.y} L${q.x},${q.y}`;
    const isHot = highlightActive && r.hot;
    const isDim = highlightActive && !isHot;
    // The animated "hot" style is for diagram flows; in board focus a kept edge simply stays undimmed.
    const hot = isHot && state.mode === "diagram" ? " hot" : "";
    const cls = `edge${hot}${isDim ? " dim" : ""}`;
    const lcls = `elabel${hot}${isDim ? " dim" : ""}`;
    const label = r.labels.join(" · ");

    s += `<path class="edge-hit" data-edge="${esc(r.id)}" data-from="${esc(r.fromId)}" data-to="${esc(r.toId)}" d="${d}"><title>${esc(label || r.id)}</title></path>`;
    s += `<path class="${cls}" d="${d}" marker-end="url(#${hot ? "arrow-hot" : "arrow"})"></path>`;
    if (label) s += `<text class="${lcls}" x="${lx}" y="${ly}">${esc(label)}</text>`;
  }
  edgesSvg.innerHTML = s;
}

// ---- Inspector Drawer & Flow Bar (Diagram mode) ------------------------------
function renderInspector() {
  if (state.mode === "uml") return renderUmlInspector();
  $("#insEdit").hidden = false;
  $("#insOpen").hidden = false;
  const ins = $("#inspector");
  const byId = nodeMap();
  const n = state.selected && byId.get(state.selected);
  if (state.mode !== "diagram" || !n) {
    ins.hidden = true;
    document.body.classList.remove("has-inspector");
    return;
  }
  ins.hidden = false;
  document.body.classList.add("has-inspector");
  const accent = n.color || "#8a82cc";
  const badge = $("#insBadge");
  badge.textContent = n.type === "card" ? (n.group || "node") : n.type === "group" ? (n.group || "subgraph") : n.type;
  badge.style.color = accent;
  badge.style.background = `${accent}22`;
  $("#insMeta").textContent = n.meta ? `${n.meta} · ${n.id}` : n.id;
  $("#insTitle").textContent = n.title;
  $("#insSub").textContent = n.subtitle || "";

  let linksHtml = "";

  // Quick subgraph actions (enter, create subgraph, collapse/expand, parent jump)
  const actions = [];
  if (n.subCanvasId) {
    actions.push(`<button class="ins-action-btn" data-drill="${esc(n.subCanvasId)}">◈ Enter Subgraph ›</button>`);
  } else if (n.type === "card" || n.type === "group") {
    actions.push(`<button class="ins-action-btn" data-create-sub="${esc(n.id)}">+ Create Subgraph</button>`);
  }
  if (n.type === "group") {
    actions.push(`<button class="ins-action-btn" data-toggle-collapse="${esc(n.id)}">${n.collapsed ? "▸ Expand Group" : "▾ Collapse Group"}</button>`);
  }
  if (n.parentId && byId.has(n.parentId)) {
    actions.push(`<button class="ins-chip" data-jump="${esc(n.parentId)}">↑ In ${esc(byId.get(n.parentId).title)}</button>`);
  }
  if (actions.length) linksHtml += `<div class="ins-actions" style="margin-bottom:12px">${actions.join("")}</div>`;

  // Contained nodes for group subgraphs
  if (n.type === "group") {
    const members = descendantsOf(n.id);
    linksHtml += `<h4>Contained Nodes (${members.length})</h4>`;
    linksHtml += members.length
      ? `<div class="ins-chips" style="margin-bottom:12px">${members.map((m) =>
          `<button class="ins-chip" data-jump="${esc(m.id)}">${esc(m.title)}${m.group ? `<span class="edge-tag">${esc(m.group)}</span>` : ""}</button>`
        ).join("")}</div>`
      : `<div style="color:var(--muted);font-size:12px;margin-bottom:12px">No member nodes assigned yet.</div>`;
  }

  // Incoming & outgoing connections (including cross-boundary for groups)
  const memberSet = new Set([n.id]);
  if (n.type === "group") for (const d of descendantsOf(n.id)) memberSet.add(d.id);

  const incoming = state.canvas.edges.filter((e) => memberSet.has(e.to) && !memberSet.has(e.from) && byId.has(e.from));
  const outgoing = state.canvas.edges.filter((e) => memberSet.has(e.from) && !memberSet.has(e.to) && byId.has(e.to));

  const chip = (targetId, dir, label) => {
    const t = byId.get(targetId);
    return `<button class="ins-chip" data-jump="${esc(targetId)}">
      <span>${dir} ${esc(t.title)}</span>
      ${label ? `<span class="edge-tag">${esc(label)}</span>` : ""}
    </button>`;
  };

  if (incoming.length || outgoing.length) {
    linksHtml += `
      ${incoming.length ? `<h4>Incoming (${incoming.length})</h4><div class="ins-chips" style="margin-bottom:10px">${incoming.map((e) => chip(e.from, "←", e.label)).join("")}</div>` : ""}
      ${outgoing.length ? `<h4>Outgoing (${outgoing.length})</h4><div class="ins-chips">${outgoing.map((e) => chip(e.to, "→", e.label)).join("")}</div>` : ""}
    `;
  } else if (n.type !== "group") {
    linksHtml += `<h4>Connections</h4><div style="color:var(--muted);font-size:12px">No arrows connected yet. Press <strong>L</strong> to link nodes.</div>`;
  }

  const linksEl = $("#insLinks");
  linksEl.innerHTML = linksHtml;
  linksEl.querySelectorAll("[data-jump]").forEach((b) => {
    b.onclick = () => jumpToNode(b.dataset.jump);
  });
  linksEl.querySelectorAll("[data-drill]").forEach((b) => {
    b.onclick = () => openSubCanvas(b.dataset.drill, n.id);
  });
  linksEl.querySelectorAll("[data-create-sub]").forEach((b) => {
    b.onclick = () => createSubgraphForNode(b.dataset.createSub);
  });
  linksEl.querySelectorAll("[data-toggle-collapse]").forEach((b) => {
    b.onclick = () => toggleCollapse(b.dataset.toggleCollapse);
  });

  const contentEl = $("#insContent");
  if (n.type === "html") {
    contentEl.innerHTML = `<h4>HTML Board</h4><p style="color:var(--muted)">Interactive HTML board rendered directly on the canvas. Click <strong>↗</strong> to open full-screen or <strong>✎</strong> to inspect source.</p>`;
  } else if (n.type === "diagram") {
    contentEl.innerHTML = `<h4>Mermaid Source</h4><pre><code>${esc(n.content)}</code></pre>`;
  } else {
    contentEl.innerHTML = n.content ? `<h4>Details</h4>${md(n.content)}` : "";
  }
}

async function toggleCollapse(groupId) {
  const n = nodeMap().get(groupId);
  if (!n || n.type !== "group") return;
  await api("PATCH", `api/nodes/${encodeURIComponent(groupId)}`, { collapsed: !n.collapsed });
}

function renderFlowBar() {
  const bar = $("#flowbar");
  const flows = state.canvas?.flows ?? [];
  if (state.mode !== "diagram" || !flows.length) {
    bar.hidden = true;
    return;
  }
  bar.hidden = false;

  const pills = $("#flowPills");
  pills.innerHTML = `<button class="flow-pill${!state.flowId ? " active" : ""}" data-flow="">Explore</button>` +
    flows.map((f) => `<button class="flow-pill${state.flowId === f.id ? " active" : ""}" data-flow="${esc(f.id)}">${esc(f.name)}</button>`).join("");

  pills.querySelectorAll("[data-flow]").forEach((b) => {
    b.onclick = () => startFlow(b.dataset.flow || null);
  });

  const flow = activeFlow();
  const nav = $("#flowNav");
  if (!flow) {
    $("#flowCaption").textContent = "Click any node to spotlight & inspect, or pick a flow.";
    nav.hidden = true;
  } else {
    const step = flow.steps[state.flowStep] ?? flow.steps[0];
    $("#flowCaption").textContent = step?.caption || "";
    nav.hidden = false;
    $("#flowCount").textContent = `${state.flowStep + 1}/${flow.steps.length}`;
    $("#flowPrev").disabled = state.flowStep <= 0;
    $("#flowNext").disabled = state.flowStep >= flow.steps.length - 1;
  }
}

async function ensureNodeVisible(nodeId) {
  const byId = nodeMap();
  let cur = byId.get(nodeId);
  while (cur?.parentId) {
    const parent = byId.get(cur.parentId);
    if (parent?.type === "group" && parent.collapsed) {
      await api("PATCH", `api/nodes/${encodeURIComponent(parent.id)}`, { collapsed: false });
      parent.collapsed = false;
    }
    cur = parent;
  }
}

async function startFlow(flowId) {
  state.flowId = flowId;
  state.flowStep = 0;
  const flow = activeFlow();
  if (flow?.steps?.length) {
    const nid = flow.steps[0].nodeId;
    await ensureNodeVisible(nid);
    select(nid, { keepFlow: true });
    panToNode(nid);
  } else {
    renderFlowBar();
    applyGraphHighlight();
  }
}

async function stepFlow(delta) {
  const flow = activeFlow();
  if (!flow?.steps?.length) return;
  const next = Math.max(0, Math.min(flow.steps.length - 1, state.flowStep + delta));
  if (next === state.flowStep) return;
  state.flowStep = next;
  const nid = flow.steps[next].nodeId;
  await ensureNodeVisible(nid);
  select(nid, { keepFlow: true });
  panToNode(nid);
}

async function jumpToNode(id) {
  state.flowId = null;
  await ensureNodeVisible(id);
  select(id);
  panToNode(id);
  state.flash.add(id);
  render();
}

function select(id, { keepFlow = false } = {}) {
  if (!keepFlow) state.flowId = null;
  state.selected = id;
  if (state.mode === "uml") { state.umlSel = null; renderUml(); }
  const rec = id && state.els.get(id);
  if (rec && rec.node.type !== "group") {
    // Raise the selected board above the others, but keep every board below the annotation layers.
    if (state.z > 90000) { state.z = 10; for (const r of state.els.values()) r.el.style.zIndex = ""; }
    rec.el.style.zIndex = ++state.z;
  }
  applyGraphHighlight();
  renderFlowBar();
  renderInspector();
  reportViewerFocus();
}

function focusNode(id) {
  const n = state.canvas?.nodes.find((x) => x.id === id);
  if (!n) return;
  if (state.mode === "ui") {
    focusDockNode(id);
    return;
  }
  if (state.mode === "board") {
    focusBoard(id);
  } else {
    select(id);
    if (state.mode === "diagram") panToNode(id);
    else fit([n], true);
  }
  state.flash.add(id);
  render();
}

// ---- loading -------------------------------------------------------------------
function rootCanvasId(id, list = state.canvases) {
  const byId = new Map(list.map((c) => [c.id, c]));
  let cur = id;
  const seen = new Set([cur]);
  while (byId.get(cur)?.parentCanvasId && byId.has(byId.get(cur).parentCanvasId) && !seen.has(byId.get(cur).parentCanvasId)) {
    cur = byId.get(cur).parentCanvasId;
    seen.add(cur);
  }
  return cur;
}

const sessionQuery = () => (state.session ? `?session=${encodeURIComponent(state.session)}` : "");

/** The bars that hang below the toolbar (flow, annotate, UML, breadcrumbs, inspector) follow its real height. */
/** Just below the toolbar, measured now: --bar-top can lag behind on load, before the toolbar has settled. */
function barTop() {
  const bar = $("#toolbar")?.getBoundingClientRect();
  return bar?.height ? Math.round(bar.bottom + 8) : 64;
}

function syncBarTop() {
  document.documentElement.style.setProperty("--bar-top", `${Math.round($("#toolbar").getBoundingClientRect().bottom + 8)}px`);
}
new ResizeObserver(syncBarTop).observe($("#toolbar"));

/** The canvas to open when none is named: the "main" canvas of the workspace. */
async function defaultCanvasId() {
  if (!state.session) return "main";
  try { return (await api("GET", `api/canvases/default${sessionQuery()}`)).id; } catch { return "main"; }
}

function renderSessionChip() {
  const chip = $("#sessionChip");
  chip.hidden = !state.session;
  chip.textContent = state.session ? `session ${state.session}` : "";
}

async function loadList() {
  const list = await api("GET", `api/canvases${sessionQuery()}`);
  state.canvases = list;
  const sel = $("#canvasSel");
  const ids = new Set(list.map((c) => c.id));
  const roots = list.filter((c) => !c.parentCanvasId || !ids.has(c.parentCanvasId));
  const activeRoot = rootCanvasId(state.canvasId, list);
  if (!roots.some((c) => c.id === activeRoot)) roots.unshift({ id: activeRoot, name: activeRoot, nodes: 0 });
  sel.innerHTML = roots.map((c) =>
    `<option value="${esc(c.id)}">${c.mode === "diagram" ? "◈ " : c.mode === "ui" ? "⊞ " : ""}${esc(c.name)} (${c.nodes})</option>`
  ).join("");
  sel.value = activeRoot;
  // Refresh subgraph node counts on visible cards
  if (state.canvas) {
    for (const rec of state.els.values()) {
      if (rec.node.type === "card" && rec.node.subCanvasId) renderCardBody(rec, rec.node);
    }
  }
  renderBreadcrumbs();
  renderRelated();
  renderNav();
}

async function loadCanvas(id, { focus, keepTrail = false, entering = false, fromHistory = false, restoreView = null, trail = null } = {}) {
  if (!fromHistory) syncNavEntry();
  if ($("#relatedDlg").open) $("#relatedDlg").close();
  for (const rec of state.els.values()) rec.el.remove();
  state.els.clear();
  state.flash.clear();
  state.selected = null;
  state.focused = null;
  state.preFocusView = null;
  state.press = null;
  state.flowId = null;
  state.flowStep = 0;
  state.dockLayout = null;
  state.dockMaximized = null;
  state.dockDrag = null;
  state.dockSplit = null;
  state.dockFlashPane = null;
  state.annDraft = null;
  state.annEditing = null;
  state.umlView = null;
  state.umlSel = null;
  state.umlDrag = null;
  if (trail) state.trail = trail.map((t) => ({ ...t }));
  else if (!keepTrail) state.trail = [];
  setLinking(false);
  state.canvasId = id;
  state.canvas = await api("GET", `api/canvases/${encodeURIComponent(id)}`);
  // A canvas link without the session still lands in the workspace that owns the canvas.
  state.session = state.canvas.session ?? "";
  const url = new URL(location.href);
  url.searchParams.set("canvas", id);
  if (state.session) url.searchParams.set("session", state.session);
  else url.searchParams.delete("session");
  url.hash = "";
  history.replaceState(null, "", url);
  renderSessionChip();
  state.mode = parseMode(state.canvas.mode);
  if (state.mode === "ui") {
    state.dockLayout = dock.normalizeLayout(state.canvas.layout, state.canvas.nodes);
  }
  syncModeChrome();
  render();
  if (entering && state.mode !== "ui") {
    world.classList.remove("entering");
    void world.offsetWidth;
    world.classList.add("entering");
  }
  if (state.mode === "ui") {
    if (focus) focusDockNode(focus);
  } else {
    let saved = null;
    try { saved = JSON.parse(localStorage.getItem(`view:${id}`)); } catch {}
    if (restoreView) { state.view = { ...restoreView }; applyView(); }
    else if (focus) { fit(); await ensureNodeVisible(focus); focusNode(focus); } // start from the overview, so leaving focus returns to it
    else if (saved && !entering) { state.view = saved; applyView(); }
    else fit();
  }
  if (!fromHistory) {
    pushNavEntry({
      id,
      name: state.canvas.name,
      trail: state.trail.map((t) => ({ ...t })),
      view: { ...state.view },
    });
  }
  reportViewerFocus();
  loadList();
}

let refreshTimer;
function scheduleRefresh() {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(async () => {
    try {
      state.canvas = await api("GET", `api/canvases/${encodeURIComponent(state.canvasId)}`);
      const nextMode = parseMode(state.canvas.mode);
      if (nextMode !== state.mode) {
        state.mode = nextMode;
        syncModeChrome();
      }
      if (state.mode === "ui" && !state.dockDrag && !state.dockSplit) {
        state.dockLayout = dock.normalizeLayout(state.canvas.layout ?? state.dockLayout, state.canvas.nodes);
      }
      render();
      renderRelated();
      if ($("#relatedDlg").open) renderLinkDialog();
      syncApps();
    } catch (e) { toast(`Refresh failed: ${e.message}`); }
  }, 40);
}

// ---- interactive app bridge (window.canvas inside HTML nodes) -------------------
/** Post a message to every running app on the shown canvas. */
function postToApps(msg) {
  for (const rec of state.els.values()) {
    if (rec.node.type !== "html") continue;
    try { rec.el.querySelector("iframe")?.contentWindow?.postMessage({ __canvas: true, ...msg }, "*"); } catch {}
  }
}

/** The shown canvas's shared store, as this page knows it. */
const sharedSnapshot = () => ({ rev: state.canvas?.sharedRev ?? 0, values: state.canvas?.shared ?? {} });

/**
 * After the canvas was loaded again (e.g. the tab was hidden and missed events): hand every app the
 * current shared store and its own state. Apps ignore what they already have.
 */
function syncApps() {
  postToApps({ kind: "shared:sync", ...sharedSnapshot() });
  for (const rec of state.els.values()) {
    if (rec.node.type !== "html") continue;
    try { rec.el.querySelector("iframe")?.contentWindow?.postMessage({ __canvas: true, kind: "state:sync", state: rec.node.state ?? null }, "*"); } catch {}
  }
}

function nodeIdForWindow(win) {
  for (const [id, rec] of state.els) {
    if (rec.el.querySelector("iframe")?.contentWindow === win) return id;
  }
  return null;
}

const resizeTimers = new Map();

window.addEventListener("message", async (e) => {
  const msg = e.data;
  if (!msg || msg.__canvas !== true || msg.kind !== "rpc") return;
  const nodeId = nodeIdForWindow(e.source);
  if (!nodeId) return; // not one of our apps
  const reply = (ok, value) => {
    try {
      e.source.postMessage({ __canvas: true, kind: "result", id: msg.id, ok, ...(ok ? { value } : { error: String(value?.message ?? value) }) }, "*");
    } catch {}
  };
  const rec = state.els.get(nodeId);
  if (!rec) return reply(false, "node is not on screen");
  const params = msg.params || {};
  try {
    switch (msg.method) {
      case "state.get":
        return reply(true, rec.node.state ?? null);
      case "state.set": {
        const saved = await api("PUT", `api/nodes/${encodeURIComponent(nodeId)}/state`, { state: params.state ?? null });
        rec.node.state = saved.state;
        return reply(true, saved.state);
      }
      case "shared.get":
        return reply(true, sharedSnapshot());
      case "shared.set": {
        // The page's own copy is updated from the event stream, in order, not from this answer.
        const change = await api("PATCH", `api/canvases/${encodeURIComponent(state.canvasId)}/shared`, {
          values: params.values ?? {},
          replace: Boolean(params.replace),
        });
        return reply(true, change);
      }
      case "emit": {
        const ev = await api("POST", `api/nodes/${encodeURIComponent(nodeId)}/events`, { type: params.type, payload: params.payload });
        return reply(true, ev);
      }
      case "notify":
        toast(String(params.text ?? ""));
        return reply(true, true);
      case "resize": {
        if (state.mode === "ui") return reply(true, true); // docked boards fill their pane
        const n = rec.node;
        // Apps ask for their own viewport size; the card also has a header and borders.
        const chromeH = Math.max(0, rec.el.offsetHeight - rec.body.clientHeight);
        const chromeW = Math.max(0, rec.el.offsetWidth - rec.body.clientWidth);
        const h = Math.round(Math.min(4000, Math.max(120, (Number(params.height) || n.h - chromeH) + chromeH)));
        const w = Math.round(Math.min(4000, Math.max(160, (Number(params.width) || n.w - chromeW) + chromeW)));
        if (h === n.h && (w === n.w || !params.width)) return reply(true, true);
        n.h = h;
        if (params.width) n.w = w;
        place(rec.el, n);
        const { active, hotEdges } = getHighlightSet();
        drawEdges(active, hotEdges);
        clearTimeout(resizeTimers.get(nodeId));
        resizeTimers.set(nodeId, setTimeout(() => {
          api("PATCH", `api/nodes/${nodeId}`, { h: n.h, w: n.w }).catch(() => {});
        }, 200));
        return reply(true, true);
      }
      case "setTitle": {
        const title = String(params.title ?? "").trim();
        if (!title) return reply(false, "title required");
        await api("PATCH", `api/nodes/${nodeId}`, { title });
        rec.node.title = title;
        rec.el.querySelector(".title").textContent = title;
        if (state.mode === "ui") renderDock();
        return reply(true, true);
      }
      case "open": {
        const id = String(params.id ?? "");
        if (!id) return reply(false, "id required");
        if (state.canvas?.nodes.some((n) => n.id === id)) {
          if (state.mode === "ui") focusDockNode(id);
          else if (state.mode === "board") focusBoard(id);
          else { select(id); panToNode(id, { zoom: 1 }); }
        }
        else if (state.canvases.some((c) => c.id === id)) await loadCanvas(id);
        else return reply(false, `no node or canvas "${id}"`);
        return reply(true, true);
      }
      case "focus":
        if (params.nodeId) {
          const id = String(params.nodeId);
          if (state.mode === "board") focusBoard(id);
          else panToNode(id);
        }
        return reply(true, true);
      default:
        return reply(false, `unknown method ${msg.method}`);
    }
  } catch (err) {
    reply(false, err);
  }
});

// ---- toasts --------------------------------------------------------------------
function toast(text, action) {
  const t = document.createElement("div");
  t.className = "toast";
  t.textContent = text;
  if (action) {
    const b = document.createElement("button");
    b.textContent = action.label;
    b.onclick = () => { action.run(); t.remove(); };
    t.appendChild(b);
  }
  $("#toasts").appendChild(t);
  setTimeout(() => t.remove(), 6000);
}

// ---- quick switcher (⌘K): jump to any board or canvas by name -------------------
const switcher = $("#switcher");
const sw = { boards: [], rows: [], index: 0, loading: false };

function openSwitcher() {
  if (switcher.open) return;
  $("#swInput").value = "";
  sw.index = 0;
  sw.boards = [];
  sw.loading = true;
  renderSwitcher();
  switcher.showModal();
  $("#swInput").focus();
  api("GET", `api/boards${sessionQuery()}`)
    .then((boards) => { sw.boards = boards; })
    .catch((e) => toast(`Could not load boards: ${e.message}`))
    .finally(() => { sw.loading = false; renderSwitcher(); });
}

function renderSwitcher() {
  const q = $("#swInput").value.trim().toLowerCase();
  const here = state.canvasId;
  const rank = (text) => {
    if (!q) return 0;
    const i = String(text).toLowerCase().indexOf(q);
    return i === 0 ? 0 : i < 0 ? 99 : 1;
  };
  const mark = (text) => {
    const s = String(text);
    const i = q ? s.toLowerCase().indexOf(q) : -1;
    if (i < 0) return esc(s);
    return `${esc(s.slice(0, i))}<mark>${esc(s.slice(i, i + q.length))}</mark>${esc(s.slice(i + q.length))}`;
  };
  const order = new Map(readingOrder().map((n, i) => [n.id, i]));
  const boards = sw.boards
    .filter((b) => !q || b.title.toLowerCase().includes(q))
    .map((b) => ({ ...b, kind: "board", r: rank(b.title), mine: b.canvasId === here ? 0 : 1 }))
    .sort((a, b) => a.r - b.r || a.mine - b.mine
      || (a.mine === 0
        ? (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0)
        : a.canvasName.localeCompare(b.canvasName) || a.title.localeCompare(b.title)));
  const canvases = state.canvases
    .filter((c) => !q || c.name.toLowerCase().includes(q) || c.id.toLowerCase().includes(q))
    .map((c) => ({ kind: "canvas", id: c.id, name: c.name, mode: c.mode, nodes: c.nodes, r: Math.min(rank(c.name), rank(c.id)) }))
    .sort((a, b) => a.r - b.r || a.name.localeCompare(b.name));

  const shownBoards = boards.slice(0, 60), shownCanvases = canvases.slice(0, 30);
  const rows = [];
  const row = (item, label, meta, icon) => {
    const i = rows.length;
    rows.push(item);
    return `<button class="sw-row${i === sw.index ? " active" : ""}" data-sw-i="${i}">${icon}` +
      `<span class="sw-name">${mark(label)}</span><span class="sw-meta">${esc(meta)}</span></button>`;
  };
  let html = "";
  if (sw.loading) {
    html = `<div class="sw-empty">Loading boards…</div>`;
  } else if (!rows.length && !boards.length && !canvases.length) {
    html = `<div class="sw-empty">${q ? `Nothing matches “${esc(q)}”.` : "Nothing here yet."}</div>`;
  } else {
    const mine = shownBoards.filter((b) => b.mine === 0), others = shownBoards.filter((b) => b.mine === 1);
    if (mine.length) {
      html += `<div class="sw-group">This canvas</div>`;
      for (const b of mine) html += row(b, b.title, b.type, `<span class="dot dot-${esc(b.type)}"></span>`);
    }
    if (others.length) {
      html += `<div class="sw-group">Boards on other canvases</div>`;
      for (const b of others) html += row(b, b.title, b.canvasName, `<span class="dot dot-${esc(b.type)}"></span>`);
    }
    if (shownCanvases.length) {
      html += `<div class="sw-group">Canvases</div>`;
      for (const c of shownCanvases) html += row(c, c.name, `${c.nodes ?? 0} items · ${c.mode ?? "board"}`, `<span class="mode">${modeIcon(c.mode)}</span>`);
    }
  }
  sw.rows = rows;
  sw.index = Math.min(sw.index, Math.max(0, rows.length - 1));
  $("#swList").innerHTML = html;
  const total = boards.length + canvases.length;
  $("#swCount").textContent = sw.loading ? "" : `${total} match${total === 1 ? "" : "es"}${total > rows.length ? ` · showing ${rows.length}` : ""}`;
  $("#swList").querySelector(".sw-row.active")?.scrollIntoView({ block: "nearest" });
}

async function switcherGo(item) {
  if (!item) return;
  switcher.close();
  if (item.kind === "canvas") return loadCanvas(item.id);
  if (item.canvasId !== state.canvasId) return loadCanvas(item.canvasId, { focus: item.id });
  if (state.mode === "board") focusBoard(item.id);
  else if (state.mode === "ui") focusDockNode(item.id);
  else jumpToNode(item.id);
}

$("#swInput").addEventListener("input", () => { sw.index = 0; renderSwitcher(); });
$("#swInput").addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const n = sw.rows.length;
    if (!n) return;
    sw.index = (sw.index + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
    renderSwitcher();
  } else if (e.key === "Enter") {
    e.preventDefault();
    switcherGo(sw.rows[sw.index]);
  }
});
$("#swList").addEventListener("mousemove", (e) => {
  const row = e.target.closest(".sw-row");
  if (!row) return;
  const i = +row.dataset.swI;
  if (i === sw.index) return;
  sw.index = i;
  for (const el of $("#swList").querySelectorAll(".sw-row.active")) el.classList.remove("active");
  row.classList.add("active");
});
$("#swList").addEventListener("click", (e) => {
  const row = e.target.closest(".sw-row");
  if (row) switcherGo(sw.rows[+row.dataset.swI]);
});
$("#swClose").onclick = () => switcher.close();
switcher.addEventListener("click", (e) => { if (e.target === e.currentTarget) e.currentTarget.close(); });
$("#quickSwitch").onclick = openSwitcher;
if (!/Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)) $("#quickSwitch").textContent = "Ctrl K";

// ---- minimap (board & diagram modes) --------------------------------------------
const minimapEl = $("#minimap");
const minimapSvg = $("#minimapSvg");
const MM = { w: 200, h: 128, pad: 6, scale: 1, ox: 0, oy: 0, raf: 0, drag: null };
// Small screens keep their own choice, folded by default: there the map would cover a good part of the canvas.
const smallScreen = matchMedia("(max-width: 720px)");
const minimapKey = () => (smallScreen.matches ? "minimap:collapsed:small" : "minimap:collapsed");
function applyMinimapPref() {
  let saved = null;
  try { saved = localStorage.getItem(minimapKey()); } catch {}
  minimapEl.classList.toggle("collapsed", saved === null ? smallScreen.matches : saved === "1");
  scheduleMinimap();
}
smallScreen.addEventListener("change", () => {
  applyMinimapPref();
  if (!smallScreen.matches) setToolbarOpen(false);
});

function minimapOpen() {
  return !minimapEl.hidden && !minimapEl.classList.contains("collapsed");
}

function scheduleMinimap() {
  if (MM.raf) return;
  MM.raf = requestAnimationFrame(() => { MM.raf = 0; drawMinimap(); });
}

function drawMinimap() {
  const on = state.mode !== "ui" && Boolean(state.canvas);
  minimapEl.hidden = !on;
  if (!on || !minimapOpen()) return;
  const v = state.view;
  // Fit the boards and the current view into the map, so the viewport marker is always inside it.
  let minX = -v.x / v.k, minY = -v.y / v.k, maxX = (innerWidth - v.x) / v.k, maxY = (innerHeight - v.y) / v.k;
  const items = state.mode === "uml"
    ? umlBoxes().map((b) => ({ id: null, type: "card", x: b.x, y: b.y, w: b.w, h: b.h, hot: false }))
    : visibleNodes().map((n) => {
      const g = effectiveGeom(n);
      return { id: n.id, type: n.type, x: g.x, y: g.y, w: g.w, h: g.h, hot: n.id === state.focused || n.id === state.selected };
    });
  for (const g of items) {
    minX = Math.min(minX, g.x); minY = Math.min(minY, g.y);
    maxX = Math.max(maxX, g.x + g.w); maxY = Math.max(maxY, g.y + g.h);
  }
  const bw = Math.max(1, maxX - minX), bh = Math.max(1, maxY - minY);
  const s = Math.min((MM.w - MM.pad * 2) / bw, (MM.h - MM.pad * 2) / bh);
  const ox = (MM.w - bw * s) / 2 - minX * s, oy = (MM.h - bh * s) / 2 - minY * s;
  MM.scale = s; MM.ox = ox; MM.oy = oy;
  let svg = "";
  for (const n of items) {
    const cls = `mm-node mm-${n.type}${n.hot ? " focused" : ""}`;
    svg += `<rect class="${cls}"${n.id ? ` data-mm-node="${esc(n.id)}"` : ""} x="${(n.x * s + ox).toFixed(1)}" y="${(n.y * s + oy).toFixed(1)}" ` +
      `width="${Math.max(2, n.w * s).toFixed(1)}" height="${Math.max(2, n.h * s).toFixed(1)}" rx="1.5"><title>${esc(n.id ?? "")}</title></rect>`;
  }
  svg += `<rect class="mm-view" x="${(-v.x / v.k * s + ox).toFixed(1)}" y="${(-v.y / v.k * s + oy).toFixed(1)}" ` +
    `width="${(innerWidth / v.k * s).toFixed(1)}" height="${(innerHeight / v.k * s).toFixed(1)}" rx="2"/>`;
  minimapSvg.innerHTML = svg;
}

minimapSvg.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  minimapSvg.setPointerCapture(e.pointerId);
  MM.drag = { sx: e.clientX, sy: e.clientY, moved: false, nodeId: e.target.closest("[data-mm-node]")?.dataset.mmNode ?? null };
});
minimapSvg.addEventListener("pointermove", (e) => {
  const d = MM.drag;
  if (!d) return;
  if (!d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) > 3) d.moved = true;
  if (!d.moved) return;
  const r = minimapSvg.getBoundingClientRect();
  const wx = (e.clientX - r.left - MM.ox) / MM.scale, wy = (e.clientY - r.top - MM.oy) / MM.scale;
  cancelAnim();
  state.view.x = innerWidth / 2 - wx * state.view.k;
  state.view.y = innerHeight / 2 - wy * state.view.k;
  applyView();
});
const endMinimapDrag = () => {
  const d = MM.drag;
  MM.drag = null;
  if (!d || d.moved || !d.nodeId) return;
  if (state.mode === "board") focusBoard(d.nodeId);
  else jumpToNode(d.nodeId);
};
minimapSvg.addEventListener("pointerup", endMinimapDrag);
minimapSvg.addEventListener("pointercancel", () => { MM.drag = null; });
$("#minimapToggle").onclick = () => {
  const collapsed = minimapEl.classList.toggle("collapsed");
  try { localStorage.setItem(minimapKey(), collapsed ? "1" : "0"); } catch {}
  scheduleMinimap();
};

applyMinimapPref();

// ---- compact toolbar on small screens: one row, the rest behind ⋯ ----------------
function setToolbarOpen(open) {
  document.body.classList.toggle("toolbar-open", open);
  $("#toolbarMore").setAttribute("aria-expanded", String(open));
}
$("#toolbarMore").onclick = () => setToolbarOpen(!document.body.classList.contains("toolbar-open"));

// ---- annotations: pin comments and draw on the canvas, then send them to the agent ----
const annotsSvg = $("#annots");
const pinsEl = $("#pins");
const annotDlg = $("#annotDlg");
const sendDlg = $("#sendDlg");
const ANN_TOOL_KEYS = { p: "pin", b: "stroke", r: "arrow", x: "rect", t: "text" };

/** Where a mark sits on the canvas: it follows its board while that board exists. */
function annotationOrigin(a) {
  const n = a.nodeId ? state.canvas?.nodes.find((x) => x.id === a.nodeId) : null;
  return n ? { x: n.x + a.x, y: n.y + a.y } : { x: a.ax, y: a.ay };
}

function activeAnnotations() {
  return (state.canvas?.annotations ?? []).filter((a) => a.status !== "resolved");
}

/** A mark's colour as it may go into a style attribute: a hex or a plain colour name, else the default red. */
const markColor = (c) => (/^(#[0-9a-f]{3,8}|[a-z]{3,20})$/i.test(String(c ?? "")) ? c : "#e05a5a");

function arrowSvg(x1, y1, x2, y2, color, cls = "") {
  color = markColor(color);
  const len = Math.hypot(x2 - x1, y2 - y1);
  if (len < 0.5) return "";
  const k = state.view.k || 1;
  const ux = (x2 - x1) / len, uy = (y2 - y1) / len;
  const hs = 11 / k, hw = 5 / k; // head size stays constant on screen
  const bx = x2 - ux * hs, by = y2 - uy * hs;
  return `<line class="ann-line${cls}" style="stroke:${color}" x1="${x1}" y1="${y1}" x2="${bx}" y2="${by}"/>` +
    `<polygon class="ann-head${cls}" style="fill:${color}" points="${x2},${y2} ${bx - uy * hw},${by + ux * hw} ${bx + uy * hw},${by - ux * hw}"/>`;
}

function annotationSvg(a, cls = "") {
  const o = annotationOrigin(a);
  if (a.kind === "stroke") {
    const pts = [];
    for (let i = 0; i + 1 < a.points.length; i += 2) pts.push(`${(o.x + a.points[i]).toFixed(1)},${(o.y + a.points[i + 1]).toFixed(1)}`);
    return pts.length > 1 ? `<polyline class="ann-stroke${cls}" style="stroke:${markColor(a.color)}" points="${pts.join(" ")}"/>` : "";
  }
  if (a.kind === "arrow") return arrowSvg(o.x, o.y, o.x + a.dx, o.y + a.dy, a.color, cls);
  if (a.kind === "rect") return `<rect class="ann-rect${cls}" style="stroke:${markColor(a.color)};fill:${markColor(a.color)}" x="${o.x}" y="${o.y}" width="${a.w}" height="${a.h}" rx="3"/>`;
  return "";
}

function draftSvg(d) {
  const c = state.annColor;
  if (d.kind === "stroke") return annotationSvg({ kind: "stroke", color: c, ax: 0, ay: 0, points: d.points }, " ann-draft");
  if (d.kind === "arrow") return arrowSvg(d.sx, d.sy, d.ex, d.ey, c, " ann-draft");
  if (d.kind === "rect") {
    return annotationSvg({
      kind: "rect", color: c, ax: Math.min(d.sx, d.ex), ay: Math.min(d.sy, d.ey),
      w: Math.abs(d.ex - d.sx), h: Math.abs(d.ey - d.sy),
    }, " ann-draft");
  }
  return "";
}

function renderAnnotations() {
  if (state.mode === "ui" || !state.canvas) {
    annotsSvg.innerHTML = "";
    pinsEl.innerHTML = "";
    return;
  }
  let svg = "", pins = "", n = 0;
  for (const a of activeAnnotations()) {
    const cls = a.status === "sent" ? " ann-sent" : "";
    if (a.kind === "pin" || a.kind === "text") {
      const o = annotationOrigin(a);
      pins += a.kind === "pin"
        ? `<button class="pin${cls}" data-ann="${esc(a.id)}" style="left:${o.x}px;top:${o.y}px;--pin:${markColor(a.color)}" title="${esc(a.text || "Comment")}"><span>${++n}</span></button>`
        : `<div class="ann-label${cls}" data-ann="${esc(a.id)}" style="left:${o.x}px;top:${o.y}px;color:${markColor(a.color)}" title="${esc(a.text)}">${esc(a.text)}</div>`;
    } else {
      svg += annotationSvg(a, cls);
    }
  }
  if (state.annDraft) svg += draftSvg(state.annDraft);
  annotsSvg.innerHTML = svg;
  pinsEl.innerHTML = pins;
  const open = activeAnnotations().filter((a) => a.status === "open").length;
  $("#annCount").textContent = open ? `(${open})` : "";
  $("#annSend").disabled = open === 0;
  $("#annClear").disabled = open === 0;
}

let annotsRaf = 0;
function scheduleAnnotations() {
  if (annotsRaf) return;
  annotsRaf = requestAnimationFrame(() => { annotsRaf = 0; renderAnnotations(); });
}

function setAnnTool(tool) {
  state.annTool = tool;
  for (const b of document.querySelectorAll("[data-ann-tool]")) b.classList.toggle("active", b.dataset.annTool === tool);
}

function setAnnColor(color) {
  state.annColor = color;
  for (const b of document.querySelectorAll("[data-ann-color]")) b.classList.toggle("active", b.dataset.annColor === color);
}

function setAnnotating(on) {
  if (on && state.mode === "ui") return;
  state.annotating = on;
  state.annDraft = null;
  document.body.classList.toggle("annotating", on);
  $("#annotbar").hidden = !on;
  $("#annotate").classList.toggle("active", on);
  if (on) { setAnnTool(state.annTool); setAnnColor(state.annColor); }
  renderAnnotations();
}

/** The board under a canvas point (later boards are on top; groups never anchor a mark). */
function annHitNode(wx, wy) {
  const nodes = visibleNodes();
  for (let i = nodes.length - 1; i >= 0; i--) {
    const n = nodes[i];
    if (n.type === "group") continue;
    const g = effectiveGeom(n);
    if (wx >= g.x && wx <= g.x + g.w && wy >= g.y && wy <= g.y + g.h) return n;
  }
  return null;
}

async function createAnnotation(canvasId, body) {
  const a = await api("POST", `api/canvases/${encodeURIComponent(canvasId)}/annotations`, body);
  if (state.canvasId === canvasId && state.canvas) state.canvas.annotations = [...(state.canvas.annotations ?? []), a];
  return a;
}

async function removeAnnotation(id) {
  await api("DELETE", `api/annotations/${encodeURIComponent(id)}`);
  if (state.canvas) state.canvas.annotations = (state.canvas.annotations ?? []).filter((a) => a.id !== id);
}

function annotationBody(a) {
  const { id, status, reply, createdAt, updatedAt, canvasId, canvasName, ...body } = a;
  return body;
}

/** Turn a finished draft (absolute canvas coordinates) into a saved mark, relative to the board it started on. */
async function finishAnnotation(d) {
  const k = state.view.k || 1;
  const rel = (v, o) => Math.round(v - o);
  let body;
  if (d.kind === "pin" || d.kind === "text") {
    body = { kind: d.kind, text: "", x: rel(d.sx, d.ox), y: rel(d.sy, d.oy), ax: Math.round(d.sx), ay: Math.round(d.sy) };
  } else if (d.kind === "stroke") {
    if (d.points.length < 4) return renderAnnotations();
    body = {
      kind: "stroke", x: rel(d.sx, d.ox), y: rel(d.sy, d.oy), ax: Math.round(d.sx), ay: Math.round(d.sy),
      points: d.points.map((v, i) => Math.round(v - (i % 2 ? d.oy : d.ox))),
    };
  } else if (d.kind === "arrow") {
    const dx = d.ex - d.sx, dy = d.ey - d.sy;
    if (Math.hypot(dx, dy) * k < 6) return renderAnnotations();
    body = { kind: "arrow", x: rel(d.sx, d.ox), y: rel(d.sy, d.oy), ax: Math.round(d.sx), ay: Math.round(d.sy), dx: Math.round(dx), dy: Math.round(dy) };
  } else {
    const w = Math.abs(d.ex - d.sx), h = Math.abs(d.ey - d.sy);
    if (w * k < 6 || h * k < 6) return renderAnnotations();
    const x = Math.min(d.sx, d.ex), y = Math.min(d.sy, d.ey);
    body = { kind: "rect", x: rel(x, d.ox), y: rel(y, d.oy), ax: Math.round(x), ay: Math.round(y), w: Math.round(w), h: Math.round(h) };
  }
  if (d.nodeId) body.nodeId = d.nodeId;
  body.color = state.annColor;
  const canvasId = state.canvasId;
  try {
    const a = await createAnnotation(canvasId, body);
    let liveId = a.id; // redo makes the mark again under a new id; undo must remove that one
    pushUndo("adding a mark", () => removeAnnotation(liveId), async () => { liveId = (await createAnnotation(canvasId, body)).id; });
    if (a.kind === "pin" || a.kind === "text") openAnnotDialog(a.id, { focus: true });
  } catch (e) {
    toast(`Could not add the mark: ${e.message}`);
  }
  renderAnnotations();
}

async function deleteAnnotationWithUndo(a) {
  const canvasId = state.canvasId;
  await removeAnnotation(a.id);
  let liveId = a.id; // undo makes the mark again under a new id; redo must remove that one
  pushUndo("deleting a mark", async () => { liveId = (await createAnnotation(canvasId, annotationBody(a))).id; }, () => removeAnnotation(liveId));
  renderAnnotations();
}

function openAnnotDialog(id, { focus = false } = {}) {
  const a = state.canvas?.annotations?.find((x) => x.id === id);
  if (!a) return;
  state.annEditing = id;
  $("#adKind").textContent = a.kind === "text" ? "LABEL" : "COMMENT";
  const n = a.nodeId ? state.canvas.nodes.find((x) => x.id === a.nodeId) : null;
  $("#adWhere").textContent = n ? `on “${n.title}”` : "on the canvas";
  const ta = $("#adText");
  ta.value = a.text;
  ta.placeholder = a.kind === "text" ? "Label text" : "What should your agent do here?";
  const reply = $("#adReply");
  reply.hidden = !a.reply;
  reply.textContent = a.reply ? `Agent: ${a.reply}` : "";
  $("#adMeta").textContent = a.status === "sent" ? "sent to the agent" : "not sent yet";
  $("#adResolve").hidden = a.status !== "sent";
  annotDlg.showModal();
  if (focus) ta.focus();
}

async function saveAnnotDialog() {
  const a = state.canvas?.annotations?.find((x) => x.id === state.annEditing);
  if (!a) return annotDlg.close();
  const text = $("#adText").value.trim();
  try {
    if (!text) {
      await deleteAnnotationWithUndo(a); // an empty comment is no comment: drop it
    } else if (text !== a.text) {
      Object.assign(a, await api("PATCH", `api/annotations/${encodeURIComponent(a.id)}`, { text }));
    }
  } catch (e) {
    toast(`Could not save: ${e.message}`);
  }
  annotDlg.close();
  renderAnnotations();
}

$("#adSave").onclick = saveAnnotDialog;
$("#adCancel").onclick = () => annotDlg.close();
$("#adDelete").onclick = async () => {
  const a = state.canvas?.annotations?.find((x) => x.id === state.annEditing);
  annotDlg.close();
  if (!a) return;
  try { await deleteAnnotationWithUndo(a); } catch (e) { toast(`Could not delete: ${e.message}`); }
};
$("#adResolve").onclick = async () => {
  const a = state.canvas?.annotations?.find((x) => x.id === state.annEditing);
  annotDlg.close();
  if (!a) return;
  try {
    Object.assign(a, await api("PATCH", `api/annotations/${encodeURIComponent(a.id)}`, { status: "resolved" }));
    renderAnnotations();
  } catch (e) { toast(`Could not update: ${e.message}`); }
};
$("#adText").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); saveAnnotDialog(); }
});

function openSendDialog() {
  const open = activeAnnotations().filter((a) => a.status === "open");
  if (!open.length) return toast("Nothing new to send — pin or draw something first.");
  const boards = new Set(open.map((a) => a.nodeId).filter(Boolean));
  $("#sdSummary").textContent = `${open.length} mark${open.length === 1 ? "" : "s"}${boards.size ? ` on ${boards.size} board${boards.size === 1 ? "" : "s"}` : ""}`;
  $("#sdMessage").value = "";
  sendDlg.showModal();
  $("#sdMessage").focus();
}

$("#sdCancel").onclick = () => sendDlg.close();
$("#sdSend").onclick = async () => {
  try {
    const r = await api("POST", `api/canvases/${encodeURIComponent(state.canvasId)}/annotations/send`, { message: $("#sdMessage").value.trim() });
    for (const a of state.canvas?.annotations ?? []) if (r.sent.includes(a.id)) a.status = "sent";
    sendDlg.close();
    renderAnnotations();
    toast(`Sent ${r.sent.length} mark${r.sent.length === 1 ? "" : "s"} to your agent.`);
  } catch (e) {
    toast(`Could not send: ${e.message}`);
  }
};
$("#sdMessage").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); $("#sdSend").click(); }
});

$("#annotate").onclick = () => setAnnotating(!state.annotating);
$("#annDone").onclick = () => setAnnotating(false);
$("#annSend").onclick = openSendDialog;
$("#annClear").onclick = async () => {
  const canvasId = state.canvasId;
  const open = activeAnnotations().filter((a) => a.status === "open").map(annotationBody);
  if (!open.length) return;
  try {
    for (const a of activeAnnotations().filter((x) => x.status === "open")) await removeAnnotation(a.id);
    let recreated = [];
    pushUndo("clearing marks",
      async () => { recreated = []; for (const b of open) recreated.push(await createAnnotation(canvasId, b)); },
      async () => { for (const a of recreated) await removeAnnotation(a.id); });
    renderAnnotations();
  } catch (e) { toast(`Could not clear: ${e.message}`); }
};
for (const b of document.querySelectorAll("[data-ann-tool]")) b.onclick = () => setAnnTool(b.dataset.annTool);
for (const b of document.querySelectorAll("[data-ann-color]")) b.onclick = () => setAnnColor(b.dataset.annColor);

// ---- UML mode: class diagram, state machines and sequences drawn from the canvas model ----
const umlSvg = $("#uml");
const CHAR_W = 7.35; // advance of the 13px monospace font
const UML_ROW = 18;

function umlModel() {
  return state.canvas?.uml ?? { classes: [], relations: [], states: [], transitions: [], sequences: [] };
}

/** The diagrams this model offers: the class diagram, one tab per state machine, one per sequence. */
function umlViews() {
  const m = umlModel();
  const views = [{ kind: "classes", label: "Classes", count: m.classes.length }];
  const machines = new Map();
  for (const s of m.states) {
    const key = s.classId ?? "";
    if (!machines.has(key)) machines.set(key, []);
    machines.get(key).push(s);
  }
  for (const [classId, states] of machines) {
    const cls = m.classes.find((c) => c.id === classId);
    views.push({ kind: "states", classId, label: cls ? `States · ${cls.name}` : "States", count: states.length });
  }
  for (const q of m.sequences) views.push({ kind: "seq", id: q.id, label: `Sequence · ${q.name}`, count: q.messages.length });
  return views;
}

function currentUmlView() {
  const views = umlViews();
  const want = state.umlView;
  return views.find((v) => v.kind === want?.kind
    && (v.kind === "classes" || (v.kind === "states" ? v.classId === want.classId : v.id === want.id))) ?? views[0];
}

const fmtAttr = (a) => `${a.visibility}${a.isStatic ? " static" : ""} ${a.name}${a.optional ? "?" : ""}: ${a.type}`;
const fmtOp = (o) => `${o.visibility}${o.isStatic ? " static" : ""}${o.isAbstract ? " abstract" : ""} ${o.name}(${o.params.map((p) => `${p.name}${p.optional ? "?" : ""}: ${p.type}`).join(", ")}): ${o.returns}`;

function classBox(c) {
  const attrs = c.attributes.map(fmtAttr);
  const ops = c.kind === "enum" ? c.values : c.operations.map(fmtOp);
  const title = c.stereotype ? `«${c.stereotype}»` : c.kind !== "class" ? `«${c.kind}»` : "";
  const longest = Math.max(c.name.length, title.length, ...attrs.map((s) => s.length), ...ops.map((s) => s.length), 0);
  const headH = title ? 50 : 34;
  const h = headH + (attrs.length ? 8 + attrs.length * UML_ROW : 0) + (ops.length ? 8 + ops.length * UML_ROW : 0) + 4;
  return { x: c.x, y: c.y, w: Math.max(170, Math.ceil(longest * CHAR_W) + 28), h, title, attrs, ops, headH };
}

function stateBox(s) {
  const actions = [s.entry && `entry / ${s.entry}`, s.do && `do / ${s.do}`, s.exit && `exit / ${s.exit}`].filter(Boolean);
  return { x: s.x, y: s.y, w: Math.max(150, Math.ceil(Math.max(s.name.length, ...actions.map((a) => a.length), 0) * CHAR_W) + 28), h: 34 + actions.length * 16, actions };
}

const SEQ = { lw: 150, gap: 60, head: 42, row: 46, top: 78 };
function seqBox(q) {
  return { x: 0, y: 0, w: Math.max(1, q.lifelines.length) * (SEQ.lw + SEQ.gap) - SEQ.gap, h: SEQ.top + q.messages.length * SEQ.row + 20 };
}

/** Geometry of everything in the current view (for fit and the minimap). */
function umlBoxes() {
  const v = currentUmlView();
  const m = umlModel();
  if (v.kind === "states") return m.states.filter((s) => (s.classId ?? "") === v.classId).map(stateBox);
  if (v.kind === "seq") {
    const q = m.sequences.find((x) => x.id === v.id);
    return q ? [seqBox(q)] : [];
  }
  return m.classes.map(classBox);
}

function edgePoint(a, b) {
  const ax = a.x + a.w / 2, ay = a.y + a.h / 2, bx = b.x + b.w / 2, by = b.y + b.h / 2;
  const dx = bx - ax, dy = by - ay;
  const t = Math.min(dx ? a.w / 2 / Math.abs(dx) : Infinity, dy ? a.h / 2 / Math.abs(dy) : Infinity);
  return { x: ax + dx * t, y: ay + dy * t };
}

const pt = (p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`;

/** Arrow head with its tip at p, pointing along ang. style: hollow (triangle) | open (two strokes) | solid. */
function umlArrow(p, ang, style) {
  const c = Math.cos(ang), s = Math.sin(ang);
  const bx = p.x - c * 12, by = p.y - s * 12;
  const l = { x: bx - s * 6, y: by + c * 6 }, r = { x: bx + s * 6, y: by - c * 6 };
  const points = `${pt(p)} ${pt(l)} ${pt(r)}`;
  return style === "open"
    ? `<polyline class="uml-marker open" points="${points} ${pt(p)}"/>`
    : `<polygon class="uml-marker${style === "solid" ? " solid" : ""}" points="${points}"/>`;
}

/** Diamond with its tip at p, extending along ang. */
function umlDiamond(p, ang, solid) {
  const c = Math.cos(ang), s = Math.sin(ang);
  const a = { x: p.x + c * 7 - s * 5, y: p.y + s * 7 + c * 5 };
  const b = { x: p.x + c * 14, y: p.y + s * 14 };
  const d = { x: p.x + c * 7 + s * 5, y: p.y + s * 7 - c * 5 };
  return `<polygon class="uml-marker${solid ? " solid" : ""}" points="${pt(p)} ${pt(a)} ${pt(b)} ${pt(d)}"/>`;
}

function classSvg(c, selected) {
  const b = classBox(c);
  let s = `<g class="uml-class${selected ? " selected" : ""}" data-uml="class" data-id="${esc(c.id)}" transform="translate(${b.x},${b.y})">` +
    `<rect class="uml-box" width="${b.w}" height="${b.h}" rx="6"/>` +
    `<path class="uml-head" d="M0 6 a6 6 0 0 1 6 -6 h${b.w - 12} a6 6 0 0 1 6 6 v${b.headH - 6} h-${b.w} z"/>`;
  if (b.title) s += `<text class="uml-stereo" x="${b.w / 2}" y="17" text-anchor="middle">${esc(b.title)}</text>`;
  s += `<text class="uml-name" x="${b.w / 2}" y="${b.title ? 38 : 23}" text-anchor="middle">${esc(c.name)}</text>`;
  let y = b.headH + UML_ROW;
  for (const a of b.attrs) { s += `<text class="uml-line" x="12" y="${y}">${esc(a)}</text>`; y += UML_ROW; }
  if (b.attrs.length && b.ops.length) { s += `<line class="uml-sep" x1="0" x2="${b.w}" y1="${y - 9}" y2="${y - 9}"/>`; y += 8; }
  for (const o of b.ops) { s += `<text class="uml-line" x="12" y="${y}">${esc(o)}</text>`; y += UML_ROW; }
  return `${s}</g>`;
}

/** A class related to itself: a loop off its top-right corner, out of the top edge and back into the right edge. */
function selfRelationSvg(r, b) {
  const sx = b.x + b.w - 36, sy = b.y;           // leaves the top edge
  const ex = b.x + b.w, ey = b.y + 30;            // comes back into the right edge
  const ox = b.x + b.w + 40, oy = b.y - 40;       // the loop's far corner
  const dashed = r.kind === "dependency" || r.kind === "realization";
  let s = `<g class="uml-rel" data-uml="relation" data-id="${esc(r.id)}">` +
    `<path class="uml-edge${dashed ? " dashed" : ""}" fill="none" d="M${sx} ${sy} V${oy} H${ox} V${ey} H${ex}"/>`;
  if (r.kind === "inheritance" || r.kind === "realization") s += umlArrow({ x: ex, y: ey }, Math.PI, "hollow");
  else if (r.kind === "dependency") s += umlArrow({ x: ex, y: ey }, Math.PI, "open");
  if (r.kind === "composition" || r.kind === "aggregation") s += umlDiamond({ x: sx, y: sy }, -Math.PI / 2, r.kind === "composition");
  if (r.name) s += `<text class="uml-label" x="${ox + 6}" y="${(oy + ey) / 2 + 4}" text-anchor="start">${esc(r.name)}</text>`;
  if (r.fromMult) s += `<text class="uml-label" x="${sx - 6}" y="${sy - 22}" text-anchor="end">${esc(r.fromMult)}</text>`;
  if (r.toMult) s += `<text class="uml-label" x="${ex + 18}" y="${ey + 16}" text-anchor="middle">${esc(r.toMult)}</text>`;
  return `${s}</g>`;
}

function relationSvg(r, boxes) {
  const a = boxes.get(r.from), b = boxes.get(r.to);
  if (!a || !b) return "";
  if (r.from === r.to) return selfRelationSvg(r, a);
  const pa = edgePoint(a, b), pb = edgePoint(b, a);
  const ang = Math.atan2(pb.y - pa.y, pb.x - pa.x);
  const dashed = r.kind === "dependency" || r.kind === "realization";
  let s = `<g class="uml-rel" data-uml="relation" data-id="${esc(r.id)}">` +
    `<line class="uml-edge${dashed ? " dashed" : ""}" x1="${pa.x.toFixed(1)}" y1="${pa.y.toFixed(1)}" x2="${pb.x.toFixed(1)}" y2="${pb.y.toFixed(1)}"/>`;
  if (r.kind === "inheritance" || r.kind === "realization") s += umlArrow(pb, ang, "hollow");
  else if (r.kind === "dependency") s += umlArrow(pb, ang, "open");
  if (r.kind === "composition" || r.kind === "aggregation") s += umlDiamond(pa, ang + Math.PI, r.kind === "composition");
  const mx = (pa.x + pb.x) / 2, my = (pa.y + pb.y) / 2;
  const nx = -Math.sin(ang), ny = Math.cos(ang); // unit normal of the line
  if (r.name) s += `<text class="uml-label" x="${mx + nx * 12}" y="${my + ny * 12}" text-anchor="middle">${esc(r.name)}</text>`;
  if (r.fromMult) s += `<text class="uml-label" x="${pa.x + nx * 14 + Math.cos(ang) * 16}" y="${pa.y + ny * 14 + Math.sin(ang) * 16}" text-anchor="middle">${esc(r.fromMult)}</text>`;
  if (r.toMult) s += `<text class="uml-label" x="${pb.x + nx * 14 - Math.cos(ang) * 16}" y="${pb.y + ny * 14 - Math.sin(ang) * 16}" text-anchor="middle">${esc(r.toMult)}</text>`;
  return `${s}</g>`;
}

function statesSvg(m, classId) {
  const states = m.states.filter((s) => (s.classId ?? "") === classId);
  const boxes = new Map(states.map((s) => [s.id, stateBox(s)]));
  // Transitions between the same two states (either way) get parallel lines, each with its label on its own side.
  const pairKey = (t) => [t.from, t.to].sort().join("|");
  const pairs = new Map();
  for (const t of m.transitions) {
    if (t.from === t.to || !boxes.has(t.from) || !boxes.has(t.to)) continue;
    if (!pairs.has(pairKey(t))) pairs.set(pairKey(t), []);
    pairs.get(pairKey(t)).push(t);
  }
  let out = "";
  for (const t of m.transitions) {
    const a = boxes.get(t.from), b = boxes.get(t.to);
    if (!a || !b) continue;
    const label = [t.event, t.guard && `[${t.guard}]`, t.action && `/ ${t.action}`].filter(Boolean).join(" ");
    let line, tip, ang, lx, ly, anchor = "middle";
    if (t.from === t.to) { // self-transition: a small loop above the state
      const cx = a.x + a.w - 30, top = a.y;
      line = `<path class="uml-edge" d="M${cx - 14} ${top} v-22 h28 v22"/>`;
      tip = { x: cx + 14, y: top }; ang = Math.PI / 2; lx = cx; ly = top - 28;
    } else {
      const group = pairs.get(pairKey(t));
      const n = group.length, k = group.indexOf(t);
      let pa = edgePoint(a, b), pb = edgePoint(b, a);
      ang = Math.atan2(pb.y - pa.y, pb.x - pa.x);
      if (n === 1) {
        lx = (pa.x + pb.x) / 2; ly = (pa.y + pb.y) / 2 - 10;
      } else {
        // The normal of the pair's line taken in one fixed direction, so opposite transitions split apart.
        const [c1, c2] = t.from < t.to ? [a, b] : [b, a];
        const can = Math.atan2(c2.y + c2.h / 2 - c1.y - c1.h / 2, c2.x + c2.w / 2 - c1.x - c1.w / 2);
        const nx = -Math.sin(can), ny = Math.cos(can);
        const off = (k - (n - 1) / 2) * 24, side = off >= 0 ? 1 : -1;
        pa = { x: pa.x + nx * off, y: pa.y + ny * off };
        pb = { x: pb.x + nx * off, y: pb.y + ny * off };
        const d = off + side * 12;
        lx = (pa.x + pb.x) / 2 + nx * (d - off); ly = (pa.y + pb.y) / 2 + ny * (d - off) + (Math.abs(ny) > 0.7 && side > 0 ? 8 : 0);
        if (Math.abs(nx) > 0.7) anchor = nx * side > 0 ? "start" : "end"; // a steep line: the label sits beside it
      }
      line = `<line class="uml-edge" x1="${pa.x.toFixed(1)}" y1="${pa.y.toFixed(1)}" x2="${pb.x.toFixed(1)}" y2="${pb.y.toFixed(1)}"/>`;
      tip = pb;
    }
    out += `<g class="uml-trans" data-uml="transition" data-id="${esc(t.id)}">${line}${umlArrow(tip, ang, "open")}` +
      (label ? `<text class="uml-label" x="${lx.toFixed(1)}" y="${ly.toFixed(1)}" text-anchor="${anchor}">${esc(label)}</text>` : "") + `</g>`;
  }
  for (const s of states) {
    const b = boxes.get(s.id);
    const selected = state.umlSel?.kind === "state" && state.umlSel.id === s.id;
    out += `<g class="uml-state${selected ? " selected" : ""}" data-uml="state" data-id="${esc(s.id)}" transform="translate(${b.x},${b.y})">` +
      `<rect class="uml-box" width="${b.w}" height="${b.h}" rx="12"/>` +
      `<text class="uml-name" x="${b.w / 2}" y="23" text-anchor="middle">${esc(s.name)}</text>`;
    let y = 42;
    for (const a of b.actions) { out += `<text class="uml-line" x="12" y="${y}">${esc(a)}</text>`; y += 16; }
    out += `</g>`;
    const cy = b.y + b.h / 2;
    if (s.initial) {
      out += `<circle class="uml-initial" cx="${b.x - 44}" cy="${cy}" r="9"/><line class="uml-edge" x1="${b.x - 35}" y1="${cy}" x2="${b.x}" y2="${cy}"/>`;
    }
    if (s.final) {
      out += `<line class="uml-edge" x1="${b.x + b.w}" y1="${cy}" x2="${b.x + b.w + 30}" y2="${cy}"/>` +
        `<circle class="uml-final" cx="${b.x + b.w + 42}" cy="${cy}" r="11"/><circle class="uml-final-dot" cx="${b.x + b.w + 42}" cy="${cy}" r="5.5"/>`;
    }
  }
  return out;
}

function seqSvg(q) {
  const box = seqBox(q);
  const cx = (id) => {
    const i = q.lifelines.findIndex((l) => l.id === id);
    return i < 0 ? 0 : i * (SEQ.lw + SEQ.gap) + SEQ.lw / 2;
  };
  let out = "";
  for (const f of q.fragments) {
    const y0 = SEQ.top + f.from * SEQ.row - 24, y1 = SEQ.top + (f.to + 1) * SEQ.row - 6;
    out += `<g class="uml-frag" data-uml="fragment" data-id="${esc(f.id)}">` +
      `<rect class="uml-box dashed" x="-16" y="${y0}" width="${box.w + 32}" height="${y1 - y0}" rx="4"/>` +
      `<path class="uml-frag-tag" d="M-16 ${y0} h66 l-10 17 h-56 z"/>` +
      `<text class="uml-line" x="-9" y="${y0 + 13}">${esc(f.kind)}</text>` +
      (f.guard ? `<text class="uml-line" x="60" y="${y0 + 14}">[${esc(f.guard)}]</text>` : "") + `</g>`;
  }
  for (const l of q.lifelines) {
    const selected = state.umlSel?.kind === "lifeline" && state.umlSel.id === l.id;
    out += `<g class="uml-lifeline${selected ? " selected" : ""}" data-uml="lifeline" data-id="${esc(l.id)}">` +
      `<rect class="uml-box" x="${cx(l.id) - SEQ.lw / 2}" y="0" width="${SEQ.lw}" height="${SEQ.head}" rx="4"/>` +
      `<text class="uml-name" x="${cx(l.id)}" y="${SEQ.head / 2 + 5}" text-anchor="middle">${esc(l.name)}</text>` +
      `<line class="uml-edge dashed" x1="${cx(l.id)}" y1="${SEQ.head}" x2="${cx(l.id)}" y2="${box.h - 6}"/></g>`;
  }
  q.messages.forEach((msg, i) => {
    const y = SEQ.top + i * SEQ.row;
    const x1 = cx(msg.from), x2 = cx(msg.to);
    const cls = msg.kind === "return" ? " dashed" : "";
    const sel = state.umlSel?.kind === "message" && state.umlSel.id === msg.id;
    let body, tip, ang, lx;
    if (msg.from === msg.to) {
      body = `<path class="uml-edge${cls}" d="M${x1} ${y} h30 v18 h-30"/>`;
      tip = { x: x1, y: y + 18 }; ang = Math.PI; lx = x1 + 34;
    } else {
      body = `<line class="uml-edge${cls}" x1="${x1}" y1="${y}" x2="${x2}" y2="${y}"/>`;
      tip = { x: x2, y }; ang = x2 > x1 ? 0 : Math.PI; lx = (x1 + x2) / 2;
    }
    const head = msg.kind === "async" ? "" : umlArrow(tip, ang, "open");
    out += `<g class="uml-msg${sel ? " selected" : ""}" data-uml="message" data-id="${esc(msg.id)}">${body}${head}` +
      `<text class="uml-label" x="${lx}" y="${y - 7}" text-anchor="${msg.from === msg.to ? "start" : "middle"}">${esc(msg.name)}</text></g>`;
  });
  return out;
}

function umlContent() {
  const v = currentUmlView();
  const m = umlModel();
  if (!m.classes.length && !m.states.length && !m.sequences.length) {
    return `<text class="uml-stereo" x="0" y="0">This canvas has an empty UML model.</text>` +
      `<text class="uml-line" x="0" y="26">Ask your agent to model something — e.g. “model the order domain as a UML class diagram”.</text>` +
      `<text class="uml-line" x="0" y="48">It builds the model with the uml_* tools, and Code turns it into TypeScript or Python.</text>`;
  }
  if (v.kind === "states") return statesSvg(m, v.classId);
  if (v.kind === "seq") {
    const q = m.sequences.find((x) => x.id === v.id);
    return q ? seqSvg(q) : "";
  }
  const boxes = new Map(m.classes.map((c) => [c.id, classBox(c)]));
  return m.relations.map((r) => relationSvg(r, boxes)).join("") +
    m.classes.map((c) => classSvg(c, state.umlSel?.kind === "class" && state.umlSel.id === c.id)).join("");
}

function renderUml() {
  const on = state.mode === "uml" && Boolean(state.canvas);
  umlSvg.innerHTML = on ? umlContent() : "";
  const bar = $("#umlbar");
  bar.hidden = !on;
  if (!on) return;
  const views = umlViews();
  const cur = currentUmlView();
  const key = (v) => (v.kind === "classes" ? "classes" : v.kind === "states" ? `states:${v.classId}` : `seq:${v.id}`);
  $("#umlViews").innerHTML = views.map((v, i) =>
    `<button class="flow-pill${key(v) === key(cur) ? " active" : ""}" data-uml-view="${i}">${esc(v.label)}<span class="uml-count">${v.count}</span></button>`).join("");
  for (const b of $("#umlViews").querySelectorAll("[data-uml-view]")) {
    b.onclick = () => {
      state.umlView = views[+b.dataset.umlView];
      state.umlSel = null;
      renderUml();
      renderInspector();
      fit(undefined, true);
    };
  }
}

function umlItem(kind, id) {
  const m = umlModel();
  if (kind === "class") return m.classes.find((c) => c.id === id);
  if (kind === "state") return m.states.find((s) => s.id === id);
  return null;
}

function renderUmlInspector() {
  const ins = $("#inspector");
  const sel = state.umlSel;
  if (!sel) {
    ins.hidden = true;
    document.body.classList.remove("has-inspector");
    return;
  }
  const m = umlModel();
  const byId = new Map(m.classes.map((c) => [c.id, c]));
  const stateById = new Map(m.states.map((s) => [s.id, s]));
  let badge = sel.kind, title = "", sub = "", meta = sel.id, body = "";
  const list = (heading, items) => (items.length ? `<h4>${heading} (${items.length})</h4><div class="ins-md">${items.map((i) => `<div>${esc(i)}</div>`).join("")}</div>` : "");
  if (sel.kind === "class") {
    const c = byId.get(sel.id);
    if (!c) return renderUmlInspectorClear();
    badge = c.kind; title = c.name; sub = c.stereotype ? `«${c.stereotype}»` : "";
    const rels = m.relations.filter((r) => r.from === c.id || r.to === c.id).map((r) => {
      const other = byId.get(r.from === c.id ? r.to : r.from);
      const arrow = r.from === c.id ? "→" : "←";
      return `${arrow} ${other?.name ?? "?"} · ${r.kind}${r.toMult ? ` · ${r.toMult}` : ""}${r.name ? ` · “${r.name}”` : ""}`;
    });
    body = list("Attributes", c.attributes.map(fmtAttr)) + list("Operations", c.operations.map(fmtOp)) + list("Enum values", c.values) + list("Relations", rels);
  } else if (sel.kind === "state") {
    const s = stateById.get(sel.id);
    if (!s) return renderUmlInspectorClear();
    const owner = s.classId ? byId.get(s.classId)?.name : null;
    badge = "state"; title = s.name; sub = [owner && `state machine of ${owner}`, s.initial && "initial", s.final && "final"].filter(Boolean).join(" · ");
    const out = m.transitions.filter((t) => t.from === s.id).map((t) => `→ ${stateById.get(t.to)?.name ?? "?"}${t.event ? ` on ${t.event}` : ""}${t.guard ? ` [${t.guard}]` : ""}${t.action ? ` / ${t.action}` : ""}`);
    const inc = m.transitions.filter((t) => t.to === s.id && t.from !== s.id).map((t) => `← ${stateById.get(t.from)?.name ?? "?"}${t.event ? ` on ${t.event}` : ""}`);
    body = list("Actions", [s.entry && `entry / ${s.entry}`, s.do && `do / ${s.do}`, s.exit && `exit / ${s.exit}`].filter(Boolean)) + list("Outgoing", out) + list("Incoming", inc);
  } else if (sel.kind === "relation") {
    const r = m.relations.find((x) => x.id === sel.id);
    if (!r) return renderUmlInspectorClear();
    badge = r.kind; title = `${byId.get(r.from)?.name ?? "?"} → ${byId.get(r.to)?.name ?? "?"}`;
    sub = [r.name && `“${r.name}”`, r.fromMult && `${r.fromMult} .. ${r.toMult ?? "1"}`].filter(Boolean).join(" · ");
  } else if (sel.kind === "lifeline" || sel.kind === "message" || sel.kind === "fragment" || sel.kind === "transition") {
    const q = m.sequences.find((x) => x.lifelines.some((l) => l.id === sel.id) || x.messages.some((x2) => x2.id === sel.id) || x.fragments.some((f) => f.id === sel.id));
    if (q) { badge = sel.kind; title = q.name; meta = `${q.id} · ${sel.id}`; }
    const msg = q?.messages.find((x) => x.id === sel.id);
    const frag = q?.fragments.find((x) => x.id === sel.id);
    const life = q?.lifelines.find((x) => x.id === sel.id);
    const trans = m.transitions.find((x) => x.id === sel.id);
    if (msg) {
      const name = (id) => q.lifelines.find((l) => l.id === id)?.name ?? "?";
      title = msg.name; sub = `${name(msg.from)} → ${name(msg.to)} · ${msg.kind}`;
    } else if (frag) { title = `${frag.kind} fragment`; sub = frag.guard ? `[${frag.guard}]` : ""; }
    else if (life) { title = life.name; sub = life.classId ? `instance of ${byId.get(life.classId)?.name ?? "?"}` : "lifeline"; }
    else if (trans) { title = `${stateById.get(trans.from)?.name ?? "?"} → ${stateById.get(trans.to)?.name ?? "?"}`; sub = [trans.event, trans.guard && `[${trans.guard}]`, trans.action && `/ ${trans.action}`].filter(Boolean).join(" "); }
    if (q && sel.kind === "lifeline") {
      body = list("Messages", q.messages.map((x, i) => `${i + 1}. ${q.lifelines.find((l) => l.id === x.from)?.name} → ${q.lifelines.find((l) => l.id === x.to)?.name}: ${x.name}${x.kind === "sync" ? "" : ` (${x.kind})`}`));
    }
  }
  ins.hidden = false;
  document.body.classList.add("has-inspector");
  const b = $("#insBadge");
  b.textContent = badge;
  b.style.color = ""; b.style.background = "";
  $("#insMeta").textContent = meta;
  $("#insTitle").textContent = title;
  $("#insSub").textContent = sub;
  $("#insLinks").innerHTML = body;
  $("#insContent").innerHTML = "";
  $("#insEdit").hidden = true;
  $("#insOpen").hidden = true;
}

function renderUmlInspectorClear() {
  state.umlSel = null;
  renderUmlInspector();
}

$("#insFocus").onclick = () => {
  if (state.mode === "uml") {
    const item = state.umlSel && umlItem(state.umlSel.kind, state.umlSel.id);
    if (item) fit([state.umlSel.kind === "class" ? classBox(item) : stateBox(item)], true);
    else fit(undefined, true);
  } else if (state.selected) panToNode(state.selected, { zoom: 1.05 });
};
$("#insClose").onclick = () => { if (state.mode === "uml") { state.umlSel = null; renderUml(); renderUmlInspector(); } else select(null); };

// ---- generated code ----
const codeDlg = $("#codeDlg");
async function showCode(lang) {
  try {
    const r = await api("GET", `api/canvases/${encodeURIComponent(state.canvasId)}/uml/code?lang=${lang}`);
    $("#cdCode").value = r.code;
    $("#cdMeta").textContent = `${state.canvas?.name ?? ""} · ${r.language}`;
    for (const b of codeDlg.querySelectorAll("[data-code-lang]")) b.classList.toggle("active", b.dataset.codeLang === lang);
  } catch (e) { toast(`Could not generate code: ${e.message}`); }
}
$("#umlCode").onclick = () => {
  if (state.mode !== "uml" || !state.canvas) return;
  codeDlg.showModal();
  showCode("typescript");
};
for (const b of codeDlg.querySelectorAll("[data-code-lang]")) b.onclick = () => showCode(b.dataset.codeLang);
$("#cdClose").onclick = () => codeDlg.close();
$("#cdCopy").onclick = async () => {
  try { await navigator.clipboard.writeText($("#cdCode").value); toast("Code copied."); } catch { $("#cdCode").select(); }
};

// ---- live updates --------------------------------------------------------------
let serverBootId = null;
// The open stream, or null while the page is hidden. A browser keeps only six connections to
// one server; a stream held by every canvas left open in a background tab used them up, and then
// the shown canvas could not fetch what its events announced.
let events = null;
function connectEvents({ catchUp = false } = {}) {
  const es = new EventSource("api/events");
  events = es;
  const status = $("#status");
  // After a gap (offline, or hidden), the canvas is loaded again once the stream is back.
  let wasDown = catchUp;
  es.onopen = () => {
    status.className = "status on";
    status.title = "live";
    status.innerHTML = '●<span class="status-word"> live</span>';
    if (wasDown && state.canvasId) { scheduleRefresh(); loadList(); }
    wasDown = false;
  };
  es.onerror = () => {
    status.className = "status off";
    status.title = "offline";
    status.innerHTML = '●<span class="status-word"> offline</span>';
    wasDown = true;
  };
  es.onmessage = async (msg) => {
    const ev = JSON.parse(msg.data);
    if (ev.kind === "hello") {
      if (serverBootId && ev.bootId && ev.bootId !== serverBootId) return location.reload();
      serverBootId = ev.bootId;
      return;
    }
    if (ev.kind === "canvases") return loadList();
    if (ev.kind === "ui-state") {
      const rec = state.els.get(ev.nodeId);
      if (rec) {
        rec.node.state = ev.state;
        rec.el.querySelector("iframe")?.contentWindow?.postMessage({ __canvas: true, kind: "state:sync", state: ev.state }, "*");
      }
      return;
    }
    if (ev.kind === "ui-shared") {
      const c = state.canvas;
      if (!c || ev.canvasId !== state.canvasId || ev.rev <= (c.sharedRev ?? 0)) return;
      const next = { ...(c.shared ?? {}), ...ev.values };
      for (const k of ev.deleted ?? []) delete next[k];
      c.shared = next;
      c.sharedRev = ev.rev;
      postToApps({ kind: "shared:change", rev: ev.rev, values: ev.values, deleted: ev.deleted ?? [] });
      return;
    }
    if (ev.kind === "ui-event") return;
    if (ev.kind === "focus") {
      if ((ev.session ?? "") !== state.session) return; // another workspace's canvas
      if (ev.canvasId !== state.canvasId) await loadCanvas(ev.canvasId, { focus: ev.nodeId });
      else if (ev.nodeId) focusNode(ev.nodeId);
      else fit(undefined, true);
      return;
    }
    if (ev.kind !== "canvas") return;
    if ((ev.session ?? "") !== state.session) return; // another workspace's canvas
    if (ev.canvasId === state.canvasId) {
      if (ev.nodeId && ev.action !== "deleted" && state.drag?.id !== ev.nodeId) state.flash.add(ev.nodeId);
      scheduleRefresh();
    } else if (ev.action === "created") {
      toast(`New “${ev.title}” on canvas ${ev.canvasId}`, {
        label: "Show",
        run: () => loadCanvas(ev.canvasId, { focus: ev.nodeId }),
      });
    }
  };
}

// ---- editor dialog -------------------------------------------------------------
const editor = $("#editor");
let editing = null;

async function openEditor(id) {
  const n = await api("GET", `api/nodes/${id}`);
  editing = n;
  editor.dataset.type = n.type;
  $("#edType").textContent = n.type;
  $("#edTitle").value = n.title;
  $("#edContent").value = n.content;
  const hasMeta = n.type === "card" || n.type === "group";
  $("#edCardFields").hidden = !hasMeta;
  if (hasMeta) {
    $("#edSub").value = n.subtitle || "";
    $("#edGroup").value = n.group || "";
    $("#edMetaIn").value = n.meta || "";
    $("#edSubCanvas").value = n.subCanvasId || "";
    $("#edColor").value = n.color || "#8a82cc";
  }
  const versions = [{ label: `v${n.history.length + 1} · current`, title: n.title, content: n.content }]
    .concat(n.history.map((h, i) => ({ label: `v${i + 1} · ${new Date(h.at).toLocaleString()}`, ...h })).reverse());
  const vs = $("#edVersions");
  vs.innerHTML = versions.map((v, i) => `<option value="${i}">${esc(v.label)}</option>`).join("");
  vs.onchange = () => {
    const v = versions[+vs.value];
    $("#edTitle").value = v.title;
    $("#edContent").value = v.content;
    $("#edMeta").textContent = +vs.value ? "Viewing an old version — Save to restore it." : "";
  };
  vs.hidden = versions.length < 2;
  $("#edMeta").textContent = `by ${n.author} · id ${n.id}`;
  editor.showModal();
  $("#edContent").focus();
}

$("#edCancel").onclick = () => editor.close();
$("#edSave").onclick = async () => {
  if (!editing) return;
  try {
    const patch = { title: $("#edTitle").value, content: $("#edContent").value };
    if (editing.type === "card" || editing.type === "group") {
      patch.subtitle = $("#edSub").value;
      patch.group = $("#edGroup").value;
      patch.meta = $("#edMetaIn").value;
      patch.subCanvasId = $("#edSubCanvas").value;
      patch.color = $("#edColor").value;
    }
    await api("PATCH", `api/nodes/${editing.id}`, patch);
    editor.close();
  } catch (e) { toast(`Save failed: ${e.message}`); }
};
$("#edContent").addEventListener("keydown", (e) => {
  if (e.key === "s" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); $("#edSave").click(); }
  if (e.key === "Tab") {
    e.preventDefault();
    const t = e.target;
    t.setRangeText("  ", t.selectionStart, t.selectionEnd, "end");
  }
});

// ---- undo / redo for the user's own edits ---------------------------------------
const editHistory = { undo: [], redo: [] };
const MAX_UNDO = 100;

function syncHistoryButtons() {
  $("#undoBtn").disabled = editHistory.undo.length === 0;
  $("#redoBtn").disabled = editHistory.redo.length === 0;
}

/** Remember something the user just did, with how to undo and redo it. */
function pushUndo(label, undo, redo) {
  editHistory.undo.push({ label, undo, redo });
  if (editHistory.undo.length > MAX_UNDO) editHistory.undo.shift();
  editHistory.redo.length = 0;
  syncHistoryButtons();
}

async function runHistory(kind) {
  const from = kind === "undo" ? editHistory.undo : editHistory.redo;
  const to = kind === "undo" ? editHistory.redo : editHistory.undo;
  const entry = from.pop();
  syncHistoryButtons();
  if (!entry) { toast(kind === "undo" ? "Nothing to undo" : "Nothing to redo"); return; }
  try {
    await (kind === "undo" ? entry.undo() : entry.redo());
    to.push(entry);
    toast(`${kind === "undo" ? "Undid" : "Redid"} ${entry.label}`);
  } catch (e) {
    toast(`Could not ${kind} ${entry.label}: ${e.message}`);
  }
  syncHistoryButtons();
}

async function applyMoves(canvasId, moves) {
  await api("PATCH", `api/canvases/${encodeURIComponent(canvasId)}/positions`, { moves });
  for (const m of moves) state.flash.add(m.id);
}

async function umlMoveTo(canvasId, moves) {
  await api("PATCH", `api/canvases/${encodeURIComponent(canvasId)}/uml/positions`, { moves });
  scheduleRefresh();
}

async function restoreDeletedNode(id) {
  await api("POST", `api/nodes/${encodeURIComponent(id)}/restore`);
  state.flash.add(id);
}

/** Delete a board after confirming; ⌘Z brings it back with the same id, content, arrows and group. */
async function deleteNodeWithUndo(id) {
  const n = state.canvas?.nodes.find((x) => x.id === id);
  if (!n) return false;
  if (!confirm(`Delete “${n.title}”?`)) return false;
  await api("DELETE", `api/nodes/${encodeURIComponent(id)}`);
  pushUndo(`deleting “${n.title}”`, () => restoreDeletedNode(id), () => api("DELETE", `api/nodes/${encodeURIComponent(id)}`));
  return true;
}

// Bound to the canvas it was made on: the undo history is shared, and the user may have switched canvases since.
const applyDockLayout = (layout, canvasId = state.canvasId) => async () => {
  if (state.canvasId !== canvasId) {
    await api("PATCH", `api/canvases/${encodeURIComponent(canvasId)}`, { layout: dock.cloneLayout(layout) });
    return;
  }
  state.dockLayout = dock.cloneLayout(layout);
  renderDock();
  persistDockLayout();
};

/** Apply a dock layout change and make it undoable. */
function changeDockLayout(label, mutate) {
  const before = dock.cloneLayout(state.dockLayout);
  const next = mutate(dock.cloneLayout(state.dockLayout));
  if (!next) return false;
  state.dockLayout = next;
  renderDock();
  persistDockLayout();
  pushUndo(label, applyDockLayout(before), applyDockLayout(next));
  return true;
}

// ---- UI mode: non-infinite dockable workspace ---------------------------------
let persistDockTimer;
function persistDockLayout() {
  if (!state.canvasId || !state.dockLayout) return;
  const payload = dock.cloneLayout(state.dockLayout);
  if (state.canvas) state.canvas.layout = payload;
  clearTimeout(persistDockTimer);
  persistDockTimer = setTimeout(() => {
    api("PATCH", `api/canvases/${encodeURIComponent(state.canvasId)}`, { layout: payload }).catch(() => {});
  }, 120);
}

function dockWorkspaceBox() {
  const top = $("#breadcrumbs").hidden ? 62 : 104;
  const hasBottomDock = !$("#navdock").hidden || !dockShelf.hidden;
  const bottom = hasBottomDock ? 58 : 12;
  return {
    x: 12,
    y: top,
    w: Math.max(240, innerWidth - 24),
    h: Math.max(180, innerHeight - top - bottom),
  };
}

function placeDockedNode(el, rect) {
  el.style.left = `${rect.x + 1}px`;
  el.style.top = `${rect.y + 1 + DOCK_TAB_H}px`;
  el.style.width = `${Math.max(1, rect.w - 2)}px`;
  el.style.height = `${Math.max(1, rect.h - 2 - DOCK_TAB_H)}px`;
}

function renderDockShelf(byId) {
  const minimized = (state.dockLayout?.minimized ?? []).filter((id) => byId.has(id));
  $("#dockRestoreAll").hidden = !minimized.length;
  if (!minimized.length) {
    dockShelf.hidden = true;
    $("#dockShelfPills").innerHTML = "";
    return;
  }
  dockShelf.hidden = false;
  $("#dockShelfPills").innerHTML = minimized.map((id) => {
    const n = byId.get(id);
    return `<button class="dock-shelf-pill" data-shelf-node="${esc(id)}" title="Click to restore or drag onto workspace to dock">` +
      `<span class="dot dot-${esc(n.type)}"></span>` +
      `<span class="pname">${esc(n.title)}</span></button>`;
  }).join("");
}

function positionDockElementsInPlace() {
  const box = dockWorkspaceBox();
  const rects = dock.computeRects(state.dockLayout?.root, box, DOCK_GAP);
  state.dockRects = rects;

  for (const [paneId, r] of rects.panes) {
    const paneEl = dockLayer.querySelector(`.dock-pane[data-pane-id="${paneId}"]`);
    if (paneEl) {
      paneEl.style.left = `${r.x}px`;
      paneEl.style.top = `${r.y}px`;
      paneEl.style.width = `${r.w}px`;
      paneEl.style.height = `${r.h}px`;
    }
    const rec = state.els.get(r.pane.active);
    if (rec) placeDockedNode(rec.el, r);
  }

  for (const s of rects.splitters) {
    const key = `${s.path.join(",")}:${s.index}`;
    const spEl = dockLayer.querySelector(`.dock-splitter[data-split-key="${key}"]`);
    if (spEl) {
      spEl.style.left = `${s.x}px`;
      spEl.style.top = `${s.y}px`;
      spEl.style.width = `${s.w}px`;
      spEl.style.height = `${s.h}px`;
      spEl.dataset.splitSpan = String(s.parentSpan);
    }
  }
}

function renderDock() {
  if (state.mode !== "ui" || !state.canvas) return;
  const byId = nodeMap();
  state.dockLayout = dock.normalizeLayout(state.dockLayout ?? state.canvas.layout, state.canvas.nodes);

  // Render shelf first so workspace height accounts for it accurately
  renderDockShelf(byId);

  if (state.dockMaximized && !dock.findPaneById(state.dockLayout.root, state.dockMaximized)) {
    state.dockMaximized = null;
  }

  const box = dockWorkspaceBox();
  let rects;
  if (state.dockMaximized) {
    const pane = dock.findPaneById(state.dockLayout.root, state.dockMaximized);
    rects = {
      panes: new Map([[pane.id, { pane, x: box.x, y: box.y, w: box.w, h: box.h }]]),
      splitters: [],
    };
  } else {
    rects = dock.computeRects(state.dockLayout.root, box, DOCK_GAP);
  }
  state.dockRects = rects;

  const activeByNode = new Map();
  let html = "";

  if (!rects.panes.size && (state.dockLayout.minimized?.length ?? 0) > 0) {
    html = `<div style="position:absolute;left:${box.x}px;top:${box.y}px;width:${box.w}px;height:${box.h}px;display:grid;place-content:center;text-align:center;gap:10px;border:1px dashed var(--border-2);border-radius:12px;color:var(--muted)">
      <div>All boards are minimized to the dock shelf below.</div>
      <div><button class="primary" data-dock-restore-all>Restore all boards</button></div>
    </div>`;
  } else {
    for (const [paneId, r] of rects.panes) {
      const pane = r.pane;
      const single = pane.tabs.length === 1;
      const isMax = state.dockMaximized === paneId;
      const isFocused = pane.active === state.selected;
      const isFlash = state.dockFlashPane === paneId;
      activeByNode.set(pane.active, r);

      const tabsHtml = pane.tabs.map((nid) => {
        const n = byId.get(nid);
        if (!n) return "";
        const isActive = nid === pane.active;
        const badge = single ? `<span class="tbadge">${esc(n.type === "html" ? "app" : n.type)}</span>` : "";
        return `<button class="dock-tab${isActive ? " active" : ""}" data-tab-node="${esc(nid)}" data-pane-id="${esc(paneId)}" title="${esc(n.title)} (drag to dock)">` +
          `<span class="dot dot-${esc(n.type)}"></span>` +
          `<span class="tname">${esc(n.title)}</span>${badge}</button>`;
      }).join("");

      html += `<div class="dock-pane${single ? " single-tab" : ""}${isMax ? " maximized" : ""}${isFocused ? " focused" : ""}${isFlash ? " flash" : ""}" ` +
        `data-pane-id="${esc(paneId)}" style="left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px">` +
        `<div class="dock-pane-head" data-pane-head="${esc(paneId)}">` +
          `<div class="dock-tabs">${tabsHtml}</div>` +
          `<div class="dock-pane-acts">` +
            `<button data-dock-act="edit" data-node="${esc(pane.active)}" title="Edit source / versions">✎</button>` +
            `<button data-dock-act="open" data-node="${esc(pane.active)}" title="Open in new tab">↗</button>` +
            `<button data-dock-act="minimize" data-node="${esc(pane.active)}" data-pane="${esc(paneId)}" title="Minimize to dock shelf">–</button>` +
            `<button data-dock-act="maximize" data-pane="${esc(paneId)}" title="${isMax ? "Restore layout (Esc)" : "Maximize pane"}">${isMax ? "⤡" : "⤢"}</button>` +
            `<button data-dock-act="del" data-node="${esc(pane.active)}" title="Delete board">✕</button>` +
          `</div>` +
        `</div>` +
      `</div>`;
    }

    for (const s of rects.splitters) {
      const pathStr = s.path.join(",");
      const key = `${pathStr}:${s.index}`;
      html += `<div class="dock-splitter ${s.dir}" data-split-key="${esc(key)}" data-split-path="${esc(pathStr)}" ` +
        `data-split-idx="${s.index}" data-split-dir="${s.dir}" data-split-span="${s.parentSpan}" ` +
        `title="Drag to resize · Double-click to equalize" ` +
        `style="left:${s.x}px;top:${s.y}px;width:${s.w}px;height:${s.h}px"></div>`;
    }
  }

  state.dockFlashPane = null;
  dockLayer.innerHTML = html;

  // Sync each node's visibility & docked rect without moving DOM nodes (preserves live iframes!)
  for (const [id, rec] of state.els) {
    const r = activeByNode.get(id);
    if (r) {
      rec.el.hidden = false;
      rec.el.classList.remove("dock-hidden");
      placeDockedNode(rec.el, r);
    } else {
      rec.el.classList.add("dock-hidden");
    }
  }
}

/** Mark the pane whose active board is selected, without rebuilding the dock chrome. */
function syncDockFocus() {
  for (const paneEl of dockLayer.querySelectorAll(".dock-pane")) {
    const pane = dock.findPaneById(state.dockLayout?.root, paneEl.dataset.paneId);
    paneEl.classList.toggle("focused", Boolean(pane) && pane.active === state.selected);
  }
}

function focusDockNode(id) {
  if (!state.canvas || !nodeMap().has(id)) return;
  let changed = false;
  if ((state.dockLayout?.minimized ?? []).includes(id)) {
    state.dockLayout = dock.restoreNode(state.dockLayout, id);
    changed = true;
  }
  const pane = dock.findPaneOfNode(state.dockLayout?.root, id);
  if (pane) {
    if (pane.active !== id) {
      state.dockLayout = dock.activateTab(state.dockLayout, pane.id, id);
      changed = true;
    }
    if (state.dockMaximized && state.dockMaximized !== pane.id) {
      state.dockMaximized = null;
    }
    state.dockFlashPane = pane.id;
  }
  state.selected = id;
  renderDock();
  if (changed) persistDockLayout();
}

// Clicking a docked board's content focuses its pane, like clicking its tab does.
world.addEventListener("pointerdown", (e) => {
  if (state.mode !== "ui" || e.button !== 0) return;
  const id = e.target.closest(".node")?.dataset.id;
  if (!id || state.selected === id) return;
  state.selected = id;
  syncDockFocus();
  reportViewerFocus();
});

function computeTabInsertIndex(paneId, clientX) {
  const paneEl = dockLayer.querySelector(`.dock-pane[data-pane-id="${paneId}"]`);
  if (!paneEl) return null;
  const tabEls = [...paneEl.querySelectorAll(".dock-tab")];
  for (let i = 0; i < tabEls.length; i++) {
    const r = tabEls[i].getBoundingClientRect();
    if (clientX < r.left + r.width / 2) return i;
  }
  return tabEls.length;
}

function updateDockDragVisuals(clientX, clientY) {
  const d = state.dockDrag;
  if (!d) return;
  dockDrop.hidden = false;
  dockGhost.style.left = `${clientX}px`;
  dockGhost.style.top = `${clientY}px`;
  dockGhost.innerHTML = `<span class="dot dot-${esc(d.type)}" style="width:7px;height:7px;border-radius:50%;display:inline-block"></span>${esc(d.title)}`;

  const box = dockWorkspaceBox();
  const target = dock.hitTestDockTarget(clientX, clientY, state.dockRects, box, d, DOCK_TAB_H);
  if (target && target.overTabBar) {
    target.insertIndex = computeTabInsertIndex(target.paneId, clientX);
  }
  d.target = target;

  if (target && target.preview) {
    dockPreview.hidden = false;
    dockPreview.style.left = `${target.preview.x}px`;
    dockPreview.style.top = `${target.preview.y}px`;
    dockPreview.style.width = `${target.preview.w}px`;
    dockPreview.style.height = `${target.preview.h}px`;
    dockPreview.innerHTML = `<span class="dock-preview-label">${esc(target.label)}</span>`;
  } else {
    dockPreview.hidden = true;
  }
}

function startDockDrag(e, { nodeId, sourcePaneId, sourceTabCount, fromShelf }) {
  const n = nodeMap().get(nodeId);
  if (!n) return;
  state.dockDrag = {
    nodeId,
    sourcePaneId,
    sourceTabCount,
    fromShelf,
    title: n.title,
    type: n.type,
    sx: e.clientX,
    sy: e.clientY,
    moved: false,
    target: null,
  };
  // From here on the apps must not react to the pointer: a docked app is an iframe, and a fast drag whose
  // first move lands on one would have its pointer events swallowed before the drag even started.
  document.body.classList.add("busy");
}

dockLayer.addEventListener("pointerdown", (e) => {
  if (state.mode !== "ui" || e.button !== 0) return;

  const splitter = e.target.closest(".dock-splitter");
  if (splitter) {
    e.preventDefault();
    const path = splitter.dataset.splitPath ? splitter.dataset.splitPath.split(",").map(Number) : [];
    const index = Number(splitter.dataset.splitIdx);
    const dir = splitter.dataset.splitDir;
    const parentSpan = Number(splitter.dataset.splitSpan) || 1;
    const split = dock.findSplitByPath(state.dockLayout?.root, path);
    if (!split) return;
    state.dockSplit = {
      path,
      index,
      dir,
      parentSpan,
      startPos: dir === "row" ? e.clientX : e.clientY,
      sizeA: split.sizes[index],
      sizeB: split.sizes[index + 1],
      moved: false,
      captured: false,
      before: dock.cloneLayout(state.dockLayout),
      el: splitter,
    };
    splitter.classList.add("active");
    document.body.classList.add("busy");
    return;
  }

  if (e.target.closest("button[data-dock-act], button[data-dock-restore-all]")) return;

  const tab = e.target.closest(".dock-tab");
  if (tab) {
    const paneId = tab.dataset.paneId;
    const nodeId = tab.dataset.tabNode;
    const pane = dock.findPaneById(state.dockLayout?.root, paneId);
    if (!pane) return;
    startDockDrag(e, {
      nodeId,
      sourcePaneId: paneId,
      sourceTabCount: pane.tabs.length,
      fromShelf: false,
    });
    return;
  }

  // Dragging empty area of pane header drags the active board of that pane
  const head = e.target.closest("[data-pane-head]");
  if (head) {
    const paneId = head.dataset.paneHead;
    const pane = dock.findPaneById(state.dockLayout?.root, paneId);
    if (!pane) return;
    startDockDrag(e, {
      nodeId: pane.active,
      sourcePaneId: paneId,
      sourceTabCount: pane.tabs.length,
      fromShelf: false,
    });
  }
});

dockShelf.addEventListener("pointerdown", (e) => {
  if (state.mode !== "ui" || e.button !== 0) return;
  const pill = e.target.closest("[data-shelf-node]");
  if (!pill) return;
  startDockDrag(e, {
    nodeId: pill.dataset.shelfNode,
    sourcePaneId: null,
    sourceTabCount: 0,
    fromShelf: true,
  });
});

dockLayer.addEventListener("click", async (e) => {
  if (state.mode !== "ui") return;
  if (e.target.closest("[data-dock-restore-all]")) {
    changeDockLayout("restoring all boards", (l) => dock.restoreAll(l));
    return;
  }
  const btn = e.target.closest("button[data-dock-act]");
  if (!btn) return;
  const act = btn.dataset.dockAct;
  const nodeId = btn.dataset.node;
  const paneId = btn.dataset.pane;
  const n = nodeId ? nodeMap().get(nodeId) : null;
  if (act === "edit" && nodeId) openEditor(nodeId);
  else if (act === "open" && nodeId) open(`api/nodes/${nodeId}/${n?.type === "html" ? "app" : "render"}`, "_blank");
  else if (act === "minimize" && nodeId) {
    if (state.dockMaximized === paneId) state.dockMaximized = null;
    changeDockLayout(`minimizing “${n?.title ?? nodeId}”`, (l) => dock.minimizeNode(l, nodeId));
  } else if (act === "maximize" && paneId) {
    state.dockMaximized = state.dockMaximized === paneId ? null : paneId;
    renderDock();
  } else if (act === "del" && nodeId) {
    await deleteNodeWithUndo(nodeId);
  }
});

dockLayer.addEventListener("dblclick", (e) => {
  if (state.mode !== "ui") return;
  const splitter = e.target.closest(".dock-splitter");
  if (splitter) {
    const path = splitter.dataset.splitPath ? splitter.dataset.splitPath.split(",").map(Number) : [];
    const index = Number(splitter.dataset.splitIdx);
    changeDockLayout("equalizing panes", (l) => dock.equalizeSplitAt(l, path, index));
    return;
  }
  const head = e.target.closest("[data-pane-head]");
  if (head && !e.target.closest("button[data-dock-act]")) {
    const paneId = head.dataset.paneHead;
    state.dockMaximized = state.dockMaximized === paneId ? null : paneId;
    renderDock();
  }
});

window.addEventListener("pointermove", (e) => {
  if (state.dockSplit) {
    const sp = state.dockSplit;
    const cur = sp.dir === "row" ? e.clientX : e.clientY;
    const deltaPx = cur - sp.startPos;
    if (Math.abs(deltaPx) > 1) sp.moved = true;
    if (sp.moved && !sp.captured) {
      sp.captured = true;
      try { sp.el.setPointerCapture(e.pointerId); } catch {}
    }
    const split = dock.findSplitByPath(state.dockLayout?.root, sp.path);
    if (!split) return;
    const sum = split.sizes.reduce((a, b) => a + b, 0) || 100;
    const deltaPct = (deltaPx / Math.max(1, sp.parentSpan)) * sum;
    if (dock.resizeSplitAt(state.dockLayout, sp.path, sp.index, sp.sizeA + deltaPct, sp.sizeB - deltaPct)) {
      positionDockElementsInPlace();
    }
    return;
  }

  if (state.dockDrag) {
    const d = state.dockDrag;
    if (!d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) > 5) {
      d.moved = true;
      // Keep the rest of the gesture on our side, even if the pointer leaves the window.
      try { dockLayer.setPointerCapture(e.pointerId); } catch {}
      if (state.dockMaximized) {
        state.dockMaximized = null;
        renderDock();
      }
      const tabEl = dockLayer.querySelector(`.dock-tab[data-tab-node="${d.nodeId}"]`);
      if (tabEl) tabEl.classList.add("dragging");
    }
    if (d.moved) updateDockDragVisuals(e.clientX, e.clientY);
  }
});

function endDockPointer() {
  document.body.classList.remove("busy"); // whatever was dragged, the apps react to the pointer again
  if (state.dockSplit) {
    const sp = state.dockSplit;
    state.dockSplit = null;
    sp.el?.classList.remove("active");
    // Only re-render after a real resize: re-rendering on every pointerup would detach the splitter
    // between the two clicks of a double-click, and the browser would no longer target it.
    if (sp.moved) {
      renderDock();
      persistDockLayout();
      pushUndo("resizing panes", applyDockLayout(sp.before), applyDockLayout(dock.cloneLayout(state.dockLayout)));
    }
    return;
  }

  if (state.dockDrag) {
    const d = state.dockDrag;
    state.dockDrag = null;
    dockDrop.hidden = true;
    dockPreview.hidden = true;

    if (d.moved) {
      if (d.target) {
        const target = d.target;
        changeDockLayout(`docking “${d.title}”`, (l) =>
          target.kind === "edge"
            ? dock.dockToEdge(l, d.nodeId, target.edge)
            : dock.dockTab(l, d.nodeId, target.paneId, target.zone, target.insertIndex));
        state.selected = d.nodeId;
        syncDockFocus();
      } else {
        renderDock(); // clears .dragging class
      }
    } else if (d.fromShelf) {
      changeDockLayout(`restoring “${d.title}”`, (l) => dock.restoreNode(l, d.nodeId));
      state.selected = d.nodeId;
      syncDockFocus();
    } else if (d.sourcePaneId) {
      const pane = dock.findPaneById(state.dockLayout?.root, d.sourcePaneId);
      const changed = pane && pane.active !== d.nodeId;
      const reselected = state.selected !== d.nodeId;
      state.dockLayout = dock.activateTab(state.dockLayout, d.sourcePaneId, d.nodeId);
      state.selected = d.nodeId;
      // A plain click on the already active board of the already focused pane changes nothing: leave the
      // DOM alone so a double-click on the pane header still reaches it.
      if (changed || reselected) renderDock();
      if (changed) persistDockLayout();
    }
  }
}

window.addEventListener("pointerup", endDockPointer);
window.addEventListener("pointercancel", endDockPointer);
window.addEventListener("resize", () => {
  if (state.mode === "ui") renderDock();
  else if (state.mode === "board" && state.focused) focusBoard(state.focused, { animate: false });
});

// ---- user-created items ----------------------------------------------------------
const TEMPLATES = {
  note: { title: "Note", content: "" },
  card: { title: "Module", subtitle: "Short role summary", group: "Service", color: "#7ab4e8", meta: "", content: "### Responsibilities\n\n- Describe what this node does\n" },
  group: { title: "Subgraph", subtitle: "Logical subsystem", group: "Subgraph", color: "#8a82cc", content: "" },
  html: {
    title: "Mockup",
    content: `<!doctype html>\n<html>\n<head>\n  <script src="https://cdn.tailwindcss.com"></script>\n</head>\n<body class="p-8 font-sans">\n  <h1 class="text-2xl font-bold">Hello</h1>\n</body>\n</html>\n`,
  },
  ui: {
    type: "html",
    title: "Interactive App",
    content: `<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8" />\n<meta name="color-scheme" content="dark" />\n<style>\n  * { box-sizing: border-box; }\n  body { margin: 0; padding: 18px; background: #0e0e0f; color: #c2c0b6; font: 13px/1.5 "JetBrains Mono", ui-monospace, monospace; }\n  h1 { margin: 0 0 8px; font-size: 14px; color: #d8d6cc; }\n  button { background: #4e46a0; color: #f0eefb; border: 0; border-radius: 6px; padding: 7px 12px; font: inherit; cursor: pointer; }\n  button:hover { background: #5e56b0; }\n</style>\n</head>\n<body>\n  <h1>Interactive Board</h1>\n  <p id="out">Count: 0</p>\n  <button id="inc">Increment &amp; Emit</button>\n  <script>\n    let count = (canvas.state.current()?.count) || 0;\n    const out = document.getElementById("out");\n    const draw = () => { out.textContent = "Count: " + count; };\n    draw();\n    document.getElementById("inc").onclick = async () => {\n      count++;\n      draw();\n      await canvas.state.set({ count });\n      canvas.emit("increment", { count });\n    };\n    canvas.on("state", (s) => { if (s && typeof s.count === "number") { count = s.count; draw(); } });\n  </script>\n</body>\n</html>\n`,
  },
  diagram: { title: "Diagram", content: "flowchart LR\n  A[Client] --> B[API]\n  B --> C[(Database)]\n" },
};

async function addItem(kind, at) {
  const tpl = TEMPLATES[kind];
  const nodeType = tpl.type || kind;
  const p = state.mode === "ui" ? { x: 0, y: 0 } : (at ?? toWorld(innerWidth / 2 - 150, innerHeight / 2 - 100));
  const n = await api("POST", `api/canvases/${encodeURIComponent(state.canvasId)}/nodes`, {
    ...tpl, type: nodeType, x: p.x, y: p.y, author: "user",
  });
  if (state.mode === "ui") state.selected = n.id;
  openEditor(n.id);
}

// ---- pointer interaction ---------------------------------------------------------
// Fingers on the canvas, by pointer id. Two of them pinch: zoom around their midpoint and pan with it.
const touches = new Map();

/** Drop whatever one finger had started (a pan, a board drag, a mark) so two fingers can pinch instead. */
function abandonGesture() {
  const d = state.drag;
  if (d?.moved) {
    const rec = state.els.get(d.id);
    if (rec) { Object.assign(rec.node, d.start); place(rec.el, rec.node); }
    for (const ch of d.childStarts) {
      const crec = state.els.get(ch.id);
      if (crec) { crec.node.x = ch.x; crec.node.y = ch.y; place(crec.el, crec.node); }
    }
    const { active, hotEdges } = getHighlightSet();
    drawEdges(active, hotEdges);
  }
  const ud = state.umlDrag;
  if (ud?.moved) { ud.item.x = ud.ox; ud.item.y = ud.oy; renderUml(); }
  if (state.annDraft) { state.annDraft = null; renderAnnotations(); }
  state.drag = null;
  state.umlDrag = null;
  state.press = null;
  state.pan = null;
  viewport.classList.remove("panning");
}

function pinchPoints() {
  const [a, b] = [...touches.values()];
  return { mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, dist: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)) };
}

function startPinch() {
  abandonGesture();
  cancelAnim();
  const { mid, dist } = pinchPoints();
  // The world point under the fingers' midpoint stays under it while they move.
  state.pinch = { dist, k: state.view.k, anchor: toWorld(mid.x, mid.y) };
}

function movePinch() {
  const p = state.pinch;
  const { mid, dist } = pinchPoints();
  const k = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, p.k * (dist / p.dist)));
  Object.assign(state.view, { k, x: mid.x - p.anchor.x * k, y: mid.y - p.anchor.y * k });
  applyView();
}

viewport.addEventListener("pointerdown", async (e) => {
  if (document.body.classList.contains("toolbar-open")) setToolbarOpen(false); // back to the canvas: fold the tools away
  if (state.mode === "ui") return;
  if (e.pointerType === "touch") {
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (touches.size === 2) {
      startPinch();
      viewport.setPointerCapture(e.pointerId);
      document.body.classList.add("busy");
      return;
    }
    if (touches.size > 2 || state.pinch) return; // a third finger, or one still down after a pinch
  }
  cancelAnim();
  if (e.target.closest("[data-ann]")) {
    state.press = null; // pins and labels handle their own click; do not start a pan or capture the pointer
    return;
  }
  if (state.mode === "uml") {
    const el = e.target.closest("[data-uml]");
    if (el && e.button === 0) {
      // Select a UML element; class and state boxes can be dragged to rearrange the diagram.
      state.press = null;
      const kind = el.dataset.uml, id = el.dataset.id;
      state.umlSel = { kind, id };
      const item = umlItem(kind, id);
      if (item) {
        state.umlDrag = { kind, id, item, sx: e.clientX, sy: e.clientY, ox: item.x, oy: item.y, moved: false };
        viewport.setPointerCapture(e.pointerId);
      }
      renderUml();
      renderUmlInspector();
      return;
    }
  }
  if (state.annotating) {
    // Annotate mode: every press on the canvas starts a mark (pins and labels are placed on release).
    if (e.button !== 0 || e.target.closest("[data-ann]")) return;
    e.preventDefault();
    const p = toWorld(e.clientX, e.clientY);
    const node = annHitNode(p.x, p.y);
    state.annDraft = {
      kind: state.annTool, nodeId: node?.id ?? null, ox: node ? node.x : 0, oy: node ? node.y : 0,
      sx: p.x, sy: p.y, ex: p.x, ey: p.y, points: [p.x, p.y], cx: e.clientX, cy: e.clientY, moved: false,
    };
    viewport.setPointerCapture(e.pointerId);
    return;
  }
  const drillBtn = e.target.closest("[data-drill]");
  if (drillBtn) return; // handled in click

  const edgeHit = e.target.closest(".edge-hit");
  if (edgeHit) {
    const eid = edgeHit.dataset.edge;
    const edge = state.canvas?.edges.find((x) => x.id === eid);
    if (!edge) return;
    if (state.linking) {
      if (confirm(`Remove arrow ${edge.label ? `“${edge.label}”` : edge.id}?`)) {
        await api("DELETE", `api/edges/${encodeURIComponent(eid)}`);
        let recreated = null;
        pushUndo("deleting an arrow",
          async () => { recreated = await api("POST", `api/canvases/_/edges`, { from: edge.from, to: edge.to, label: edge.label }); },
          async () => { if (recreated) await api("DELETE", `api/edges/${encodeURIComponent(recreated.id)}`); });
      }
      return;
    }
    if (state.mode === "diagram") {
      const fromId = edgeHit.dataset.from, toId = edgeHit.dataset.to;
      jumpToNode(state.selected === toId ? fromId : toId);
      return;
    }
  }

  const nodeEl = e.target.closest(".node");
  state.downNode = nodeEl ? nodeEl.dataset.id : null;
  state.press = { id: state.downNode, sx: e.clientX, sy: e.clientY, moved: false, focusable: false };
  if (nodeEl) {
    const id = nodeEl.dataset.id;
    if (state.linking && e.button === 0 && !e.target.closest("button")) {
      state.press = null;
      if (!state.linkFrom) {
        state.linkFrom = id;
        applyGraphHighlight();
      } else if (state.linkFrom === id) {
        state.linkFrom = null;
        applyGraphHighlight();
      } else {
        const label = prompt("Arrow label (optional):", "") ?? "";
        await api("POST", `api/canvases/_/edges`, { from: state.linkFrom, to: id, label: label.trim() || undefined });
        state.linkFrom = null;
        applyGraphHighlight();
      }
      return;
    }

    const n = state.els.get(id).node;
    const isSubgraphClick = state.mode === "diagram" && Boolean(n.subCanvasId) && !e.altKey && e.button === 0 && !e.target.closest("button, .nid, .resize");
    const mode = e.target.classList.contains("resize")
      ? "resize"
      : (e.target.closest(".head") || n.type === "card" || (n.type === "group" && n.collapsed))
        ? "move"
        : null;
    // On a touchscreen a finger on a board's content pans the canvas (a mouse there selects text
    // instead), so the board is only selected if the finger lifts without moving.
    const touchPan = e.pointerType === "touch" && e.button === 0 && !mode && !e.target.closest("button, .nid");
    if (!isSubgraphClick && !touchPan) select(id);
    if (e.button !== 0 || e.target.closest("button, .nid")) return;
    // A plain click (no drag) focuses the board; controls and the resize corner do not.
    state.press.focusable = !e.target.closest(".resize, [data-drill]");
    if (touchPan) {
      state.press.selectOnTap = true;
      state.pan = { sx: e.clientX, sy: e.clientY, vx: state.view.x, vy: state.view.y };
      viewport.classList.add("panning");
      viewport.setPointerCapture(e.pointerId);
      document.body.classList.add("busy");
      return;
    }
    if (!mode) return;
    const childStarts = mode === "move" && n.type === "group"
      ? descendantsOf(id).map((c) => ({ id: c.id, x: c.x, y: c.y }))
      : [];
    state.drag = {
      id, mode, sx: e.clientX, sy: e.clientY,
      start: { x: n.x, y: n.y, w: n.w, h: n.h },
      geom: { x: n.x, y: n.y, w: n.w, h: n.h },
      childStarts,
      enterSubgraph: isSubgraphClick ? n.subCanvasId : null,
      moved: false,
    };
  } else {
    if (state.linking) { state.linkFrom = null; applyGraphHighlight(); }
    // Deselecting (and leaving focus) waits for pointerup, so a drag that starts on empty space only pans.
    state.pan = { sx: e.clientX, sy: e.clientY, vx: state.view.x, vy: state.view.y };
    viewport.classList.add("panning");
  }
  viewport.setPointerCapture(e.pointerId);
  document.body.classList.add("busy");
});

viewport.addEventListener("pointermove", (e) => {
  if (e.pointerType === "touch" && touches.has(e.pointerId)) {
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (state.pinch) {
      if (touches.size === 2) movePinch();
      return;
    }
  }
  const ud = state.umlDrag;
  if (ud) {
    const k = state.view.k || 1;
    const dx = (e.clientX - ud.sx) / k, dy = (e.clientY - ud.sy) / k;
    if (Math.abs(dx) + Math.abs(dy) > 3) ud.moved = true;
    if (ud.moved) {
      ud.item.x = Math.round(ud.ox + dx);
      ud.item.y = Math.round(ud.oy + dy);
      renderUml();
      scheduleMinimap();
    }
    return;
  }
  const ad = state.annDraft;
  if (ad) {
    if (Math.hypot(e.clientX - ad.cx, e.clientY - ad.cy) > 3) ad.moved = true;
    const p = toWorld(e.clientX, e.clientY);
    if (ad.kind === "stroke") {
      const last = ad.points.length;
      if (Math.hypot(p.x - ad.points[last - 2], p.y - ad.points[last - 1]) * state.view.k > 2) ad.points.push(p.x, p.y);
    } else {
      ad.ex = p.x;
      ad.ey = p.y;
    }
    scheduleAnnotations();
    return;
  }
  if (state.press && Math.hypot(e.clientX - state.press.sx, e.clientY - state.press.sy) > 4) state.press.moved = true;
  if (state.pan) {
    state.view.x = state.pan.vx + e.clientX - state.pan.sx;
    state.view.y = state.pan.vy + e.clientY - state.pan.sy;
    applyView();
  } else if (state.drag) {
    const d = state.drag, k = state.view.k;
    const dx = (e.clientX - d.sx) / k, dy = (e.clientY - d.sy) / k;
    if (Math.abs(dx) + Math.abs(dy) > 3) d.moved = true;
    if (d.moved && state.press) state.press.moved = true;
    if (!d.moved) return;
    if (d.mode === "move") {
      d.geom.x = Math.round(d.start.x + dx);
      d.geom.y = Math.round(d.start.y + dy);
      const rdx = d.geom.x - d.start.x, rdy = d.geom.y - d.start.y;
      for (const ch of d.childStarts) {
        const crec = state.els.get(ch.id);
        if (!crec) continue;
        crec.node.x = ch.x + rdx;
        crec.node.y = ch.y + rdy;
        place(crec.el, crec.node);
      }
    } else {
      d.geom.w = Math.round(Math.max(160, d.start.w + dx));
      d.geom.h = Math.round(Math.max(88, d.start.h + dy));
    }
    const rec = state.els.get(d.id);
    Object.assign(rec.node, d.geom);
    place(rec.el, rec.node);
    const { active, hotEdges } = getHighlightSet();
    drawEdges(active, hotEdges);
    scheduleAnnotations(); // marks attached to this board follow it
  }
});

async function endPointer(e) {
  if (e?.pointerType === "touch") {
    touches.delete(e.pointerId);
    if (state.pinch) {
      // The pinch ends with its first lifted finger; the other one does nothing until it lifts too.
      if (touches.size < 2) {
        state.pinch = null;
        scheduleMinimap();
      }
      if (!touches.size) document.body.classList.remove("busy");
      return;
    }
  }
  document.body.classList.remove("busy");
  viewport.classList.remove("panning");
  state.pan = null;
  const ad = state.annDraft;
  state.annDraft = null;
  const ud = state.umlDrag;
  state.umlDrag = null;
  if (ud?.moved) {
    const canvasId = state.canvasId;
    const after = [{ kind: ud.kind, id: ud.id, x: ud.item.x, y: ud.item.y }];
    const before = [{ ...after[0], x: ud.ox, y: ud.oy }];
    try {
      await api("PATCH", `api/canvases/${encodeURIComponent(canvasId)}/uml/positions`, { moves: after });
      pushUndo(`moving a ${ud.kind} box`,
        () => umlMoveTo(canvasId, before), () => umlMoveTo(canvasId, after));
    } catch (err) { toast(`Move failed: ${err.message}`); }
  }
  if (ad) {
    if (e?.type !== "pointercancel" && (ad.kind === "pin" || ad.kind === "text" || ad.moved)) await finishAnnotation(ad);
    else renderAnnotations();
    return;
  }
  const d = state.drag;
  state.drag = null;
  const p = state.press;
  state.press = null;
  const clicked = Boolean(p) && !p.moved && e?.type !== "pointercancel";
  if (d && !d.moved && d.enterSubgraph) {
    openSubCanvas(d.enterSubgraph, d.id);
    return;
  }
  if (clicked) {
    if (p.id) {
      if (p.selectOnTap && state.els.has(p.id)) select(p.id);
      if (p.focusable) focusBoard(p.id); // board mode only; other modes ignore it
    } else {
      select(null);
      unfocusBoard(); // back to the overview
    }
  }
  if (d?.moved) {
    const canvasId = state.canvasId;
    const rdx = d.geom.x - d.start.x, rdy = d.geom.y - d.start.y;
    const before = [{ id: d.id, ...d.start }, ...d.childStarts.map((c) => ({ id: c.id, x: c.x, y: c.y }))];
    const after = [{ id: d.id, ...d.geom }, ...d.childStarts.map((c) => ({ id: c.id, x: c.x + rdx, y: c.y + rdy }))];
    try {
      if (d.childStarts.length) await api("PATCH", `api/canvases/${encodeURIComponent(canvasId)}/positions`, { moves: after });
      else await api("PATCH", `api/nodes/${d.id}`, d.geom);
      const title = state.canvas?.nodes.find((x) => x.id === d.id)?.title ?? d.id;
      pushUndo(`${d.mode === "resize" ? "resizing" : "moving"} “${title}”`,
        () => applyMoves(canvasId, before), () => applyMoves(canvasId, after));
    } catch (err) { toast(`Move failed: ${err.message}`); }
  }
}
viewport.addEventListener("pointerup", endPointer);
viewport.addEventListener("pointercancel", endPointer);

viewport.addEventListener("click", async (e) => {
  const mark = e.target.closest("[data-ann]");
  if (mark) {
    openAnnotDialog(mark.dataset.ann);
    return;
  }
  const drill = e.target.closest("[data-drill]");
  if (drill) {
    const id = drill.closest(".node")?.dataset.id;
    openSubCanvas(drill.dataset.drill, id);
    return;
  }
  const b = e.target.closest("button[data-act]");
  if (!b) return;
  const id = b.closest(".node").dataset.id;
  const n = state.els.get(id)?.node;
  if (b.dataset.act === "inspect") select(id);
  if (b.dataset.act === "collapse") toggleCollapse(id);
  if (b.dataset.act === "edit") openEditor(id);
  if (b.dataset.act === "open") open(`api/nodes/${id}/${n?.type === "html" ? "app" : "render"}`, "_blank");
  if (b.dataset.act === "del") await deleteNodeWithUndo(id);
});

viewport.addEventListener("dblclick", (e) => {
  if (state.mode === "ui") return;
  // Pointer capture retargets the dblclick to the viewport, so fall back to the
  // node we recorded on pointerdown.
  const nodeEl = e.target.closest(".node") ||
    (state.downNode ? document.querySelector(`.node[data-id="${state.downNode}"]`) : null);
  if (nodeEl) {
    const n = state.els.get(nodeEl.dataset.id)?.node;
    if (n?.subCanvasId) openSubCanvas(n.subCanvasId, n.id);
    else if (n?.type === "group") toggleCollapse(n.id);
    else if (n?.type === "html") panToNode(n.id, { zoom: 1 }); // make the live app usable at 1:1
    return;
  }
  addItem(state.mode === "diagram" ? "card" : "note", toWorld(e.clientX, e.clientY));
});

viewport.addEventListener("wheel", (e) => {
  if (state.mode === "ui") return; // non-infinite workspace: never pan or zoom
  if (!(e.ctrlKey || e.metaKey) && e.target.closest(".body")) {
    const b = e.target.closest(".body");
    if (b.scrollHeight > b.clientHeight || b.scrollWidth > b.clientWidth) return;
  }
  e.preventDefault();
  if (e.ctrlKey || e.metaKey) zoomAt(e.clientX, e.clientY, Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0025)));
  else { cancelAnim(); state.view.x -= e.deltaX; state.view.y -= e.deltaY; applyView(); }
}, { passive: false });

// ---- toolbar & drawer events ----------------------------------------------------
$("#zoomIn").onclick = () => zoomAt(innerWidth / 2, innerHeight / 2, 1.25);
$("#zoomOut").onclick = () => zoomAt(innerWidth / 2, innerHeight / 2, 0.8);
$("#zoomPct").onclick = () => zoomAt(innerWidth / 2, innerHeight / 2, 1 / state.view.k);
$("#fit").onclick = () => fit(undefined, true);
$("#dockReset").onclick = () => {
  if (state.mode !== "ui" || !state.canvas) return;
  state.dockMaximized = null;
  changeDockLayout("auto-tiling the boards", () => dock.autoLayout(state.canvas.nodes));
};
$("#dockRestoreAll").onclick = () => {
  if (state.mode !== "ui" || !state.dockLayout) return;
  changeDockLayout("restoring all boards", (l) => dock.restoreAll(l));
};
document.querySelectorAll("[data-add]").forEach((b) => (b.onclick = () => addItem(b.dataset.add)));
document.querySelectorAll("[data-mode]").forEach((b) => (b.onclick = () => setMode(b.dataset.mode)));
$("#linkMode").onclick = () => setLinking(!state.linking);
$("#canvasSel").onchange = (e) => loadCanvas(e.target.value);
$("#linkCanvas").onclick = openRelatedDialog;
$("#editLinks").onclick = openRelatedDialog;
$("#rdClose").onclick = () => $("#relatedDlg").close();
$("#rdDone").onclick = () => $("#relatedDlg").close();
$("#rdSearch").oninput = renderLinkDialog;
$("#relatedDlg").addEventListener("click", (e) => { if (e.target === e.currentTarget) e.currentTarget.close(); });
$("#navBack").onclick = () => goNav(-1);
$("#navFwd").onclick = () => goNav(1);
$("#newCanvas").onclick = async () => {
  const name = prompt("Canvas name");
  if (!name) return;
  const c = await api("POST", "api/canvases", { name, mode: state.mode, session: state.session || undefined });
  loadCanvas(c.id);
};
$("#delCanvas").onclick = async () => {
  if (!confirm(`Delete canvas “${state.canvas?.name}” and everything on it?`)) return;
  await api("DELETE", `api/canvases/${encodeURIComponent(state.canvasId)}`);
  loadCanvas(await defaultCanvasId());
};
// ---- .acanvas bundles: download a canvas with everything connected to it, or open one ----
$("#exportCanvas").onclick = () => {
  if (!state.canvasId) return;
  const a = document.createElement("a");
  a.href = `api/canvases/${encodeURIComponent(state.canvasId)}/bundle`;
  a.download = "";
  document.body.appendChild(a);
  a.click();
  a.remove();
};
$("#importCanvas").onclick = () => $("#importFile").click();
$("#importFile").onchange = async (e) => {
  const file = e.target.files?.[0];
  e.target.value = "";
  if (file) await importBundleFile(file);
};

async function importBundleFile(file) {
  try {
    const params = new URLSearchParams();
    if (state.session) params.set("session", state.session);
    const r = await fetch(`api/bundles/import${params.size ? `?${params}` : ""}`, {
      method: "POST",
      headers: { "content-type": "application/zip" },
      body: file,
    });
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(j.error || r.statusText);
    toast(`Opened “${file.name}”: ${j.imported.length} canvas${j.imported.length === 1 ? "" : "es"}.`);
    await loadCanvas(j.root);
  } catch (err) {
    toast(`Could not open ${file.name}: ${err.message}`);
  }
}

const draggedBundle = (e) => [...(e.dataTransfer?.items ?? [])].some((i) => i.kind === "file");
addEventListener("dragover", (e) => {
  if (!draggedBundle(e)) return;
  e.preventDefault();
  e.dataTransfer.dropEffect = "copy";
});
addEventListener("drop", (e) => {
  const file = [...(e.dataTransfer?.files ?? [])].find((f) => f.name.toLowerCase().endsWith(".acanvas"));
  if (!draggedBundle(e)) return;
  e.preventDefault(); // never let the browser navigate away to a dropped file
  if (file) importBundleFile(file);
  else toast("Drop an .acanvas file to open it.");
});

$("#sessionChip").onclick = () => {
  const next = prompt("Session id (leave empty for the default workspace):", state.session);
  if (next === null) return;
  const url = new URL(location.href);
  if (next.trim()) url.searchParams.set("session", next.trim());
  else url.searchParams.delete("session");
  url.searchParams.delete("canvas");
  url.hash = "";
  location.href = url.toString();
};

$("#flowPrev").onclick = () => stepFlow(-1);
$("#flowNext").onclick = () => stepFlow(1);
$("#focusPrev").onclick = () => hopReading(-1);
$("#focusNext").onclick = () => hopReading(1);
$("#focusExit").onclick = () => { select(null); unfocusBoard(); };
$("#undoBtn").onclick = () => runHistory("undo");
$("#redoBtn").onclick = () => runHistory("redo");
$("#insClose").onclick = () => select(null);
$("#insFocus").onclick = () => state.selected && panToNode(state.selected, { zoom: 1.05 });
$("#insEdit").onclick = () => state.selected && openEditor(state.selected);
$("#insOpen").onclick = () => state.selected && open(`api/nodes/${state.selected}/render`, "_blank");

addEventListener("keydown", (e) => {
  const mod = e.metaKey || e.ctrlKey;
  const key = e.key.toLowerCase();
  if (mod && !e.altKey && key === "k") {
    e.preventDefault();
    if (switcher.open) switcher.close();
    else if (!document.querySelector("dialog[open]")) openSwitcher();
    return;
  }
  if (e.target.closest("input, textarea, select, dialog")) return;
  if (mod && !e.altKey && key === "z") { e.preventDefault(); runHistory(e.shiftKey ? "redo" : "undo"); return; }
  if (mod && !e.altKey && key === "y") { e.preventDefault(); runHistory("redo"); return; }
  if (state.mode !== "ui" && !mod && !e.altKey && key === "a") { setAnnotating(!state.annotating); return; }
  if (state.annotating && !mod && !e.altKey && ANN_TOOL_KEYS[key]) { setAnnTool(ANN_TOOL_KEYS[key]); return; }
  if (state.mode !== "ui" && (e.key === "f" || e.key === "F")) fit(undefined, true);
  if (state.mode !== "ui" && (e.key === "l" || e.key === "L")) setLinking(!state.linking);
  if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); goNav(-1); return; }
  if (e.altKey && e.key === "ArrowRight") { e.preventDefault(); goNav(1); return; }
  if (state.mode === "board" && !e.altKey && !e.ctrlKey && !e.metaKey) {
    const dir = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" }[e.key];
    if (dir) { e.preventDefault(); hopFocus(dir); return; }
    // Tab hops between boards, unless the user is tabbing through the toolbar.
    if (e.key === "Tab" && !e.target.closest("button, a, [tabindex]")) {
      e.preventDefault();
      hopReading(e.shiftKey ? -1 : 1);
      return;
    }
  }
  if (e.key === "Backspace") {
    if (navigateUp()) e.preventDefault();
  }
  if (e.key === "Escape") {
    if (state.annotating) setAnnotating(false);
    else if (state.mode === "ui" && state.dockMaximized) { state.dockMaximized = null; renderDock(); }
    else if (state.linking) setLinking(false);
    else if (state.focused) { select(null); unfocusBoard(); }
    else if (state.selected || state.flowId) select(null);
    else navigateUp();
  }
  if (state.flowId && e.key === "ArrowLeft") { e.preventDefault(); stepFlow(-1); }
  if (state.flowId && e.key === "ArrowRight") { e.preventDefault(); stepFlow(1); }
});

// ---- boot ----------------------------------------------------------------------
const params = new URLSearchParams(location.search);
state.session = params.get("session") || "";
const hashParams = new URLSearchParams(location.hash.slice(1));
const hashNode = hashParams.get("node");
const hashBox = hashParams.get("box");
if (hashBox) document.body.classList.add("framing"); // a clean frame for screenshots: boards and marks only
await loadCanvas(params.get("canvas") || await defaultCanvasId(), { focus: hashNode || undefined });
if (hashBox) {
  const [x, y, w, h] = hashBox.split(",").map(Number);
  if ([x, y, w, h].every(Number.isFinite)) {
    const box = visibleRect();
    const k = Math.min(1.5, box.width / Math.max(1, w), box.height / Math.max(1, h));
    state.view = { k, x: box.left + (box.width - w * k) / 2 - x * k, y: box.top + (box.height - h * k) / 2 - y * k };
    applyView();
  }
}
if (!document.hidden) connectEvents();
// Hidden (a background tab): no stream. Shown again: a new one, and what changed meanwhile.
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    events?.close();
    events = null;
  } else if (!events) {
    connectEvents({ catchUp: true });
  }
});
migrateLocalLinks();
addEventListener("hashchange", () => {
  const id = new URLSearchParams(location.hash.slice(1)).get("node");
  if (id && id !== state.focused && state.canvas?.nodes.some((n) => n.id === id)) focusNode(id);
});
libsReady.then(() => {
  if (!state.canvas) return;
  for (const rec of state.els.values()) {
    if (rec.node.type === "note" || rec.node.type === "diagram") fillBody(rec, rec.node);
  }
  renderInspector();
});
