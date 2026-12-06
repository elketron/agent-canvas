// File-backed store: one JSON file per canvas in data/canvases/.
import { mkdirSync, readdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";

export type NodeType = "html" | "diagram" | "note" | "card" | "group";
export type CanvasMode = "board" | "diagram" | "ui" | "uml";
export type Author = "agent" | "user";

export type DockNode =
  | {
      type: "split";
      dir: "row" | "col";
      children: DockNode[];
      sizes: number[];
    }
  | {
      type: "pane";
      id: string;
      tabs: string[];
      active?: string;
    };

export interface DockLayout {
  root: DockNode | null;
  minimized?: string[];
}

export interface Version { title: string; content: string; at: string }

export interface CanvasNode {
  id: string;
  type: NodeType;
  title: string;
  content: string; // html source | mermaid source | markdown (details for card/group)
  subtitle?: string;
  group?: string;
  color?: string;
  meta?: string;
  parentId?: string;    // parent group node id (for in-canvas subgraphs)
  collapsed?: boolean;  // for group nodes: collapses children & reroutes edges
  subCanvasId?: string; // optional drill-down child canvas id
  state?: unknown;      // live app state for html nodes (set via canvas.state, not versioned)
  x: number; y: number; w: number; h: number;
  author: Author;
  rev: number; // bumps when title/content/card metadata change (not on move/resize)
  createdAt: string;
  updatedAt: string;
  history: Version[]; // previous versions, newest last
}

export interface Edge { id: string; from: string; to: string; label?: string }

// ---- annotations: marks and comments the user puts on a canvas for the agent ----
export type AnnotationKind = "pin" | "text" | "stroke" | "arrow" | "rect";
export type AnnotationStatus = "open" | "sent" | "resolved";

export interface Annotation {
  id: string;
  kind: AnnotationKind;
  text: string;           // comment (pin) or label (text); empty for drawings
  nodeId?: string;        // board this mark is attached to — it moves with the board
  x: number; y: number;   // position, relative to the board when nodeId is set
  ax: number; ay: number; // absolute canvas position when it was made (fallback once the board is gone)
  w: number; h: number;   // rect size
  dx: number; dy: number; // arrow end, relative to x/y
  points: number[];       // stroke points relative to x/y: x0,y0,x1,y1,…
  color: string;
  status: AnnotationStatus; // open = not sent yet, sent = with the agent, resolved = done (hidden)
  reply: string;          // the agent's answer, shown on the mark
  createdAt: string;
  updatedAt: string;
}

export interface AnnotationBatch { id: string; annotationIds: string[]; message: string; at: string }

// ---- UML model: classes, relations, state machines and interaction sequences (mode="uml") ----
export interface UmlParam { name: string; type: string; optional?: boolean }
export interface UmlAttribute { name: string; type: string; visibility: string; isStatic: boolean; optional?: boolean }
export interface UmlOperation { name: string; params: UmlParam[]; returns: string; visibility: string; isAbstract: boolean; isStatic: boolean }
export interface UmlClass {
  id: string;
  kind: "class" | "interface" | "enum";
  name: string;
  stereotype?: string; // e.g. "abstract", "entity"
  attributes: UmlAttribute[];
  operations: UmlOperation[];
  values: string[]; // enum literals
  x: number; y: number;
}
export type UmlRelationKind = "association" | "inheritance" | "realization" | "composition" | "aggregation" | "dependency";
export interface UmlRelation {
  id: string;
  kind: UmlRelationKind;
  from: string; to: string; // class ids
  name?: string;
  fromMult?: string; toMult?: string; // "1", "0..1", "0..*", "1..*"
  fromRole?: string; toRole?: string;
}
export interface UmlState {
  id: string;
  name: string;
  classId?: string; // the class whose state machine this state belongs to; unset = a standalone machine
  entry?: string; exit?: string; do?: string;
  initial: boolean; final: boolean;
  x: number; y: number;
}
export interface UmlTransition { id: string; from: string; to: string; event?: string; guard?: string; action?: string }
export interface UmlLifeline { id: string; name: string; classId?: string }
export interface UmlMessage { id: string; from: string; to: string; name: string; kind: "sync" | "async" | "return" }
export interface UmlFragment { id: string; kind: "alt" | "loop" | "opt" | "par"; guard: string; from: number; to: number }
export interface UmlSequence { id: string; name: string; lifelines: UmlLifeline[]; messages: UmlMessage[]; fragments: UmlFragment[] }
export interface UmlModel { classes: UmlClass[]; relations: UmlRelation[]; states: UmlState[]; transitions: UmlTransition[]; sequences: UmlSequence[] }

export interface FlowStep {
  nodeId: string;
  caption: string;
  edges?: string[];
}

export interface CanvasFlow {
  id: string;
  name: string;
  steps: FlowStep[];
}

export interface Canvas {
  id: string;
  name: string;
  mode?: CanvasMode;
  session?: string; // workspace this canvas belongs to; unset = the default workspace
  layout?: DockLayout; // dockable workspace layout (used in mode="ui")
  parentCanvasId?: string;
  flows?: CanvasFlow[];
  annotations?: Annotation[];
  annotationBatches?: AnnotationBatch[];
  uml?: UmlModel;
  links?: string[]; // related canvas ids (symmetric, persisted with both canvases)
  shared?: Record<string, unknown>; // state shared by every UI board on the canvas (canvas.shared), by key
  sharedRev?: number; // bumps on every change to `shared`, so boards can order updates
  createdAt: string;
  updatedAt: string;
  nodes: CanvasNode[];
  edges: Edge[];
}

export class HttpError extends Error {
  constructor(public status: number, message: string) { super(message); }
}

export const DATA_DIR = process.env.CANVAS_DATA_DIR ?? join(import.meta.dir, "..", "data", "canvases");
mkdirSync(DATA_DIR, { recursive: true });

const MAX_HISTORY = 25;
const GAP = 80;
const WRAP_X = 4200;

export const DEFAULT_SIZE: Record<NodeType, { w: number; h: number }> = {
  html: { w: 960, h: 640 },
  diagram: { w: 720, h: 480 },
  note: { w: 300, h: 220 },
  card: { w: 260, h: 118 },
  group: { w: 620, h: 360 },
};

const canvases = new Map<string, Canvas>();
for (const f of readdirSync(DATA_DIR)) {
  if (!f.endsWith(".json")) continue;
  try {
    const c = JSON.parse(readFileSync(join(DATA_DIR, f), "utf8")) as Canvas;
    canvases.set(c.id, c);
  } catch (e) {
    console.error(`skipping unreadable canvas file ${f}:`, e);
  }
}
// Normalise related-canvas links: unique, no self-links, only existing canvases.
for (const c of canvases.values()) {
  if (!Array.isArray(c.links)) { delete c.links; continue; }
  const links = [...new Set(c.links.map(String))].filter((id) => id !== c.id && canvases.has(id));
  if (links.length) c.links = links;
  else delete c.links;
}

const now = () => new Date().toISOString();
const shortId = () => crypto.randomUUID().replaceAll("-", "").slice(0, 8);
const slugify = (s: string) =>
  s.toLowerCase().trim().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 48) || "canvas";

function save(c: Canvas) {
  c.updatedAt = now();
  writeFileSync(join(DATA_DIR, `${c.id}.json`), JSON.stringify(c, null, 2));
}

export function listCanvases(session?: string) {
  const want = session ? session : undefined; // "" / omitted = the default workspace, "*" = every workspace
  return [...canvases.values()]
    .filter((c) => session === "*" || (c.session ?? undefined) === want)
    .map((c) => ({
      id: c.id,
      name: c.name,
      mode: c.mode ?? "board",
      ...(c.session ? { session: c.session } : {}),
      ...(c.parentCanvasId ? { parentCanvasId: c.parentCanvasId } : {}),
      links: c.links ?? [],
      nodes: c.nodes.length,
      updatedAt: c.updatedAt,
    }))
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
}

/** Workspaces in use, with how many canvases each holds (the default workspace has id null). */
export function listSessions() {
  const counts = new Map<string, number>();
  for (const c of canvases.values()) {
    const key = c.session ?? "";
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return [...counts.entries()]
    .map(([id, canvases]) => ({ id: id || null, canvases }))
    .sort((a, b) => (a.id ?? "").localeCompare(b.id ?? ""));
}

export function getCanvas(id: string): Canvas {
  const c = canvases.get(id);
  if (!c) {
    if (id === "main") return createCanvas("main");
    throw new HttpError(404, `canvas "${id}" not found`);
  }
  return c;
}

/** Every board on every canvas (or of one workspace), as a flat index for the quick switcher. */
export function listBoards(session?: string) {
  const want = session ? session : undefined;
  return [...canvases.values()]
    .filter((c) => session === "*" || (c.session ?? undefined) === want)
    .flatMap((c) => c.nodes.map((n) => ({ canvasId: c.id, canvasName: c.name, id: n.id, title: n.title, type: n.type })));
}

function parseMode(mode: unknown): CanvasMode {
  return mode === "diagram" ? "diagram" : mode === "ui" ? "ui" : mode === "uml" ? "uml" : "board";
}

function sanitizeDockNode(
  raw: any,
  seen: Set<string>,
  mapId?: (id: string) => string | undefined,
): DockNode | null {
  if (!raw || typeof raw !== "object") return null;
  if (raw.type === "pane") {
    const rawTabs = Array.isArray(raw.tabs) ? raw.tabs : [];
    const tabs: string[] = [];
    for (const t of rawTabs) {
      const mapped = mapId ? mapId(String(t)) : String(t);
      if (!mapped || seen.has(mapped)) continue;
      seen.add(mapped);
      tabs.push(mapped);
    }
    if (!tabs.length) return null;
    const rawActive = raw.active !== undefined ? (mapId ? mapId(String(raw.active)) : String(raw.active)) : undefined;
    const active = rawActive && tabs.includes(rawActive) ? rawActive : tabs[0];
    const id = typeof raw.id === "string" && raw.id.trim() ? raw.id.trim() : `p-${shortId()}`;
    return { type: "pane", id, tabs, active };
  }
  if (raw.type === "split" && (raw.dir === "row" || raw.dir === "col") && Array.isArray(raw.children)) {
    const children: DockNode[] = [];
    const sizes: number[] = [];
    const rawSizes = Array.isArray(raw.sizes) ? raw.sizes : [];
    for (let i = 0; i < raw.children.length; i++) {
      const ch = sanitizeDockNode(raw.children[i], seen, mapId);
      if (!ch) continue;
      const sz = typeof rawSizes[i] === "number" && Number.isFinite(rawSizes[i]) && rawSizes[i] > 0 ? rawSizes[i] : 1;
      children.push(ch);
      sizes.push(sz);
    }
    if (!children.length) return null;
    if (children.length === 1) return children[0];
    const total = sizes.reduce((a, b) => a + b, 0) || 1;
    return { type: "split", dir: raw.dir, children, sizes: sizes.map((s) => Number(((s / total) * 100).toFixed(3))) };
  }
  return null;
}

function sanitizeDockLayout(raw: unknown, mapId?: (id: string) => string | undefined): DockLayout | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const obj = raw as any;
  const seen = new Set<string>();
  const root = sanitizeDockNode(obj.root, seen, mapId);
  const minimized: string[] = [];
  if (Array.isArray(obj.minimized)) {
    for (const m of obj.minimized) {
      const mapped = mapId ? mapId(String(m)) : String(m);
      if (!mapped || seen.has(mapped)) continue;
      seen.add(mapped);
      minimized.push(mapped);
    }
  }
  if (!root && !minimized.length) return { root: null };
  return minimized.length ? { root, minimized } : { root };
}

/** Create a canvas. In a workspace its id is prefixed with the workspace slug, so ids never collide across sessions. */
export function createCanvas(name: string, mode: CanvasMode = "board", parentCanvasId?: string, session?: string): Canvas {
  const sess = optStr(session);
  const base = sess ? `${slugify(sess)}-${slugify(name)}` : slugify(name);
  let id = base;
  // "default" is reserved: /api/canvases/default names a workspace's main canvas.
  for (let i = 2; canvases.has(id) || id === "default"; i++) id = `${base}-${i}`;
  const validMode = parseMode(mode);
  const c: Canvas = {
    id,
    name,
    mode: validMode,
    ...(parentCanvasId ? { parentCanvasId: String(parentCanvasId) } : {}),
    ...(sess ? { session: sess } : {}),
    createdAt: now(),
    updatedAt: now(),
    nodes: [],
    edges: [],
    links: [],
  };
  canvases.set(id, c);
  save(c);
  return c;
}

/** The "main" canvas of a workspace, created on first use. */
export function defaultCanvas(session?: string): Canvas {
  const sess = optStr(session);
  const existing = [...canvases.values()].find((c) => (c.session ?? undefined) === sess && c.name.toLowerCase() === "main");
  return existing ?? createCanvas("main", "board", undefined, sess);
}

export function updateCanvas(
  id: string,
  patch: {
    name?: string;
    mode?: CanvasMode;
    layout?: DockLayout | null;
    parentCanvasId?: string | null;
    flows?: CanvasFlow[];
  },
): Canvas {
  const c = getCanvas(id);
  if (patch.name !== undefined && String(patch.name).trim()) c.name = String(patch.name).trim();
  if (patch.mode === "board" || patch.mode === "diagram" || patch.mode === "ui" || patch.mode === "uml") c.mode = patch.mode;
  if (patch.layout !== undefined) {
    if (patch.layout === null) delete c.layout;
    else {
      const validIds = new Set(c.nodes.map((n) => n.id));
      const clean = sanitizeDockLayout(patch.layout, (nid) => (validIds.has(nid) ? nid : undefined));
      if (clean) c.layout = clean;
      else delete c.layout;
    }
  }
  if (patch.parentCanvasId !== undefined) {
    if (patch.parentCanvasId) c.parentCanvasId = String(patch.parentCanvasId);
    else delete c.parentCanvasId;
  }
  if (Array.isArray(patch.flows)) {
    c.flows = patch.flows
      .filter((f) => f && typeof f.name === "string" && Array.isArray(f.steps))
      .map((f) => ({
        id: f.id ? String(f.id) : slugify(f.name),
        name: String(f.name),
        steps: f.steps
          .filter((s) => s && typeof s.nodeId === "string")
          .map((s) => ({
            nodeId: String(s.nodeId),
            caption: String(s.caption ?? ""),
            ...(Array.isArray(s.edges) ? { edges: s.edges.map(String) } : {}),
          })),
      }));
  }
  save(c);
  return c;
}

export function deleteCanvas(id: string): string[] {
  if (!canvases.delete(id)) throw new HttpError(404, `canvas "${id}" not found`);
  rmSync(join(DATA_DIR, `${id}.json`), { force: true });
  const affected: string[] = [];
  for (const other of canvases.values()) {
    if (!Array.isArray(other.links) || !other.links.includes(id)) continue;
    other.links = other.links.filter((x) => x !== id);
    if (!other.links.length) delete other.links;
    save(other);
    affected.push(other.id);
  }
  return affected;
}

/** Link or unlink two canvases as related. Links are symmetric and idempotent. */
export function linkCanvases(a: string, b: string, on = true): { canvas: Canvas; linked: Canvas } {
  if (a === b) throw new HttpError(400, "a canvas cannot link to itself");
  const ca = getCanvas(a);
  const cb = getCanvas(b);
  const apply = (from: Canvas, to: string) => {
    const set = new Set(Array.isArray(from.links) ? from.links : []);
    if (on) set.add(to); else set.delete(to);
    const next = [...set].filter((id) => id !== from.id && canvases.has(id));
    if (next.length) from.links = next;
    else delete from.links;
  };
  apply(ca, cb.id);
  apply(cb, ca.id);
  save(ca);
  save(cb);
  return { canvas: ca, linked: cb };
}

/**
 * The canvases that belong with `rootIds`: the roots, their drill-down canvases (subCanvasId) and child
 * canvases (parentCanvasId), recursively, and with `links` also related canvases and everything that
 * belongs with them. Parents are not followed: exporting a sub-canvas does not pull in the canvas above it.
 */
export function connectedCanvases(rootIds: string[], opts: { links?: boolean } = {}): Canvas[] {
  const out = new Map<string, Canvas>();
  const queue = rootIds.map((id) => getCanvas(id).id);
  while (queue.length) {
    const id = queue.shift()!;
    if (out.has(id)) continue;
    const c = canvases.get(id);
    if (!c) continue;
    out.set(id, c);
    for (const n of c.nodes) if (n.subCanvasId && canvases.has(n.subCanvasId)) queue.push(n.subCanvasId);
    for (const other of canvases.values()) if (other.parentCanvasId === id) queue.push(other.id);
    if (opts.links) for (const l of c.links ?? []) if (canvases.has(l)) queue.push(l);
  }
  return [...out.values()];
}

export interface ImportedCanvas { originalId: string; id: string; name: string }

const NODE_TYPES: NodeType[] = ["html", "diagram", "note", "card", "group"];

/**
 * Import canvas snapshots as new canvases. IDs are always remapped so an import
 * never overwrites anything; references (links, parents, subCanvasId, edges,
 * group parents, flow steps) are remapped when their target is in the batch.
 */
export function importCanvasSnapshots(snapshots: Canvas[], namePrefix = "", session?: string): ImportedCanvas[] {
  if (!Array.isArray(snapshots) || !snapshots.length) throw new HttpError(400, "no canvases to import");

  const seen = new Set<string>();
  const prepared = snapshots.map((raw, i) => {
    if (!raw || typeof raw !== "object") throw new HttpError(400, `canvas ${i + 1} is not an object`);
    const data = raw as any;
    if (!Array.isArray(data.nodes) || !Array.isArray(data.edges)) {
      throw new HttpError(400, `canvas ${i + 1} is missing nodes/edges arrays`);
    }
    const originalId = optStr(data.id) ?? `import-${i + 1}`;
    if (seen.has(originalId)) throw new HttpError(400, `duplicate canvas id "${originalId}" in bundle`);
    seen.add(originalId);
    const baseName = optStr(data.name) ?? originalId;
    // Check what can be refused (shared values, board states over their limits) before any canvas is made,
    // so a refused bundle leaves nothing behind.
    if (data.shared && typeof data.shared === "object" && !Array.isArray(data.shared)) cleanShared(Object.entries(data.shared));
    for (const rn of data.nodes) if (rn && typeof rn === "object" && rn.state !== undefined && rn.state !== null) normaliseState(rn.state);
    return {
      originalId,
      raw: data,
      name: namePrefix ? `${namePrefix}${baseName}` : baseName,
      mode: parseMode(data.mode),
      // Imported into the caller's workspace when one is given, otherwise each canvas keeps its own.
      session: optStr(session) ?? optStr(data.session),
    };
  });

  // Pass 1: create empty shells with fresh canvas ids.
  const idMap = new Map<string, string>();
  const shells = prepared.map((p) => {
    const canvas = createCanvas(p.name, p.mode, undefined, p.session);
    idMap.set(p.originalId, canvas.id);
    return { p, canvas };
  });
  const remapCanvas = (id: unknown) => {
    const key = optStr(id);
    return key ? idMap.get(key) : undefined;
  };

  // Node and edge ids are globally unique in this store — allocate fresh ones.
  const usedNodeIds = new Set<string>();
  for (const c of canvases.values()) for (const n of c.nodes) usedNodeIds.add(n.id);
  const usedEdgeIds = new Set<string>();
  for (const c of canvases.values()) for (const e of c.edges) usedEdgeIds.add(e.id);
  const newNodeId = () => {
    let id = shortId();
    while (usedNodeIds.has(id)) id = shortId();
    usedNodeIds.add(id);
    return id;
  };
  const newEdgeId = () => {
    let id = `e-${shortId()}`;
    while (usedEdgeIds.has(id)) id = `e-${shortId()}`;
    usedEdgeIds.add(id);
    return id;
  };

  // Pass 2: rebuild nodes/edges/flows with remapped references.
  for (const { p, canvas } of shells) {
    const data = p.raw;
    const rawNodes: any[] = data.nodes;
    const nodeIdMap = new Map<string, string>();
    for (const rn of rawNodes) {
      if (!rn || typeof rn !== "object") continue;
      const oldId = optStr(rn.id);
      if (!oldId || nodeIdMap.has(oldId)) continue;
      nodeIdMap.set(oldId, newNodeId());
    }

    const nodes: CanvasNode[] = [];
    for (const rn of rawNodes) {
      if (!rn || typeof rn !== "object") continue;
      const oldId = optStr(rn.id);
      const newId = oldId ? nodeIdMap.get(oldId) : undefined;
      if (!oldId || !newId) continue;
      const type: NodeType = NODE_TYPES.includes(rn.type) ? rn.type : "note";
      const size = DEFAULT_SIZE[type];
      const parentOld = optStr(rn.parentId);
      const parentId = parentOld && parentOld !== oldId ? nodeIdMap.get(parentOld) : undefined;
      const subCanvasId = remapCanvas(rn.subCanvasId);
      const subtitle = optStr(rn.subtitle);
      const group = optStr(rn.group);
      const color = optStr(rn.color);
      const meta = optStr(rn.meta);
      const state = rn.state !== undefined && rn.state !== null ? normaliseState(rn.state) : undefined;
      const rawHistory: any[] = Array.isArray(rn.history) ? rn.history : [];
      const history: Version[] = rawHistory
        .filter((v) => v && typeof v.title === "string" && typeof v.content === "string")
        .slice(-MAX_HISTORY)
        .map((v) => ({
          title: String(v.title),
          content: String(v.content),
          at: typeof v.at === "string" ? v.at : now(),
        }));
      nodes.push({
        id: newId,
        type,
        title: String(rn.title ?? "Imported item"),
        content: String(rn.content ?? ""),
        ...(subtitle ? { subtitle } : {}),
        ...(group ? { group } : {}),
        ...(color ? { color } : {}),
        ...(meta ? { meta } : {}),
        ...(parentId ? { parentId } : {}),
        ...(type === "group" && rn.collapsed ? { collapsed: true } : {}),
        ...(subCanvasId ? { subCanvasId } : {}),
        ...(state !== undefined ? { state } : {}),
        x: num(rn.x) ?? 0,
        y: num(rn.y) ?? 0,
        w: Math.max(80, num(rn.w) ?? size.w),
        h: Math.max(80, num(rn.h) ?? size.h),
        author: rn.author === "user" ? "user" : "agent",
        rev: Math.max(1, num(rn.rev) ?? 1),
        createdAt: typeof rn.createdAt === "string" ? rn.createdAt : now(),
        updatedAt: typeof rn.updatedAt === "string" ? rn.updatedAt : now(),
        history,
      });
    }

    const edgeIdMap = new Map<string, string>();
    const edges: Edge[] = [];
    for (const re of Array.isArray(data.edges) ? data.edges : []) {
      if (!re || typeof re !== "object") continue;
      const from = nodeIdMap.get(optStr(re.from) ?? "");
      const to = nodeIdMap.get(optStr(re.to) ?? "");
      if (!from || !to || from === to) continue;
      const id = newEdgeId();
      const oldEdgeId = optStr(re.id);
      if (oldEdgeId) edgeIdMap.set(oldEdgeId, id);
      const label = optStr(re.label);
      edges.push({ id, from, to, ...(label ? { label } : {}) });
    }

    const flows: CanvasFlow[] = (Array.isArray(data.flows) ? data.flows : [])
      .filter((f: any) => f && typeof f.name === "string" && Array.isArray(f.steps))
      .map((f: any) => ({
        id: optStr(f.id) ?? slugify(String(f.name)),
        name: String(f.name),
        steps: (f.steps as any[])
          .filter((s) => s && typeof s.nodeId === "string")
          .map((s) => {
            const nodeId = nodeIdMap.get(String(s.nodeId));
            if (!nodeId) return null;
            const edges = Array.isArray(s.edges)
              ? s.edges.map((e: unknown) => edgeIdMap.get(String(e))).filter((x): x is string => Boolean(x))
              : undefined;
            return {
              nodeId,
              caption: String(s.caption ?? ""),
              ...(edges && edges.length ? { edges } : {}),
            } as FlowStep;
          })
          .filter((s): s is FlowStep => Boolean(s)),
      }));

    const links = [...new Set(
      (Array.isArray(data.links) ? data.links : [])
        .map((x: unknown) => remapCanvas(x))
        .filter((x): x is string => Boolean(x) && x !== canvas.id),
    )];

    const annotationIdMap = new Map<string, string>();
    const annotations: Annotation[] = [];
    for (const ra of Array.isArray(data.annotations) ? data.annotations : []) {
      const cleaned = cleanAnnotation(ra, (oldId) => nodeIdMap.get(oldId));
      if (!cleaned) continue;
      const oldId = optStr(ra.id);
      const fresh = `a-${shortId()}`;
      if (oldId) annotationIdMap.set(oldId, fresh);
      cleaned.id = fresh;
      annotations.push(cleaned);
    }
    const annotationBatches: AnnotationBatch[] = (Array.isArray(data.annotationBatches) ? data.annotationBatches : [])
      .map((b: any) => ({
        id: `b-${shortId()}`,
        annotationIds: (Array.isArray(b?.annotationIds) ? b.annotationIds : [])
          .map((x: unknown) => annotationIdMap.get(String(x)))
          .filter((x): x is string => Boolean(x)),
        message: String(b?.message ?? "").slice(0, MAX_TEXT),
        at: typeof b?.at === "string" ? b.at : now(),
      }))
      .filter((b) => b.annotationIds.length)
      .slice(-MAX_BATCHES);

    canvas.nodes = nodes;
    canvas.edges = edges;
    if (flows.length) canvas.flows = flows;
    else delete canvas.flows;
    const uml = data.uml ? cleanUml(data.uml) : null;
    if (uml && (uml.classes.length || uml.states.length || uml.sequences.length)) canvas.uml = uml;
    if (annotations.length) canvas.annotations = annotations;
    if (annotationBatches.length) canvas.annotationBatches = annotationBatches;
    if (links.length) canvas.links = links;
    else delete canvas.links;
    if (data.shared && typeof data.shared === "object" && !Array.isArray(data.shared)) {
      const shared = cleanShared(Object.entries(data.shared));
      if (shared.size) {
        canvas.shared = Object.fromEntries(shared);
        canvas.sharedRev = 1;
      }
    }
    const remappedLayout = sanitizeDockLayout(data.layout, (oldId) => nodeIdMap.get(oldId));
    if (remappedLayout && (remappedLayout.root || remappedLayout.minimized?.length)) canvas.layout = remappedLayout;
    else delete canvas.layout;
    const parentCanvasId = remapCanvas(data.parentCanvasId);
    if (parentCanvasId && parentCanvasId !== canvas.id) canvas.parentCanvasId = parentCanvasId;
    else delete canvas.parentCanvasId;
    if (typeof data.createdAt === "string") canvas.createdAt = data.createdAt;
    save(canvas);
  }

  return shells.map(({ p, canvas }) => ({
    originalId: p.originalId,
    id: canvas.id,
    name: canvas.name,
  }));
}

export function findNode(nodeId: string): { canvas: Canvas; node: CanvasNode } {
  for (const canvas of canvases.values()) {
    const node = canvas.nodes.find((n) => n.id === nodeId);
    if (node) return { canvas, node };
  }
  throw new HttpError(404, `node "${nodeId}" not found`);
}

/** Place a new node to the right of the most recent one, wrapping into a new row. */
function autoPlace(c: Canvas, w: number): { x: number; y: number } {
  if (c.nodes.length === 0) return { x: 0, y: 0 };
  const last = c.nodes.reduce((a, b) => (a.createdAt > b.createdAt ? a : b));
  const x = last.x + last.w + GAP;
  if (x + w <= WRAP_X) return { x, y: last.y };
  const bottom = Math.max(...c.nodes.map((n) => n.y + n.h));
  return { x: 0, y: bottom + GAP * 1.5 };
}

const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? Math.round(v) : undefined);

const optStr = (v: unknown) => (v !== undefined && v !== null && String(v).trim() !== "" ? String(v) : undefined);

const MAX_STATE_BYTES = 128 * 1024;

/** JSON-normalise an app state value and enforce a size cap. */
function normaliseState(value: unknown): unknown {
  let json: string;
  try {
    json = JSON.stringify(value ?? null);
  } catch {
    throw new HttpError(400, "state must be JSON-serialisable");
  }
  if (json.length > MAX_STATE_BYTES) {
    throw new HttpError(413, `state is ${Math.round(json.length / 1024)} KB, limit is ${MAX_STATE_BYTES / 1024} KB`);
  }
  return JSON.parse(json);
}

export function addNode(canvasId: string, input: Partial<CanvasNode> & { children?: string[] }): CanvasNode {
  const c = getCanvas(canvasId);
  const type = input.type as NodeType;
  if (!["html", "diagram", "note", "card", "group"].includes(type)) throw new HttpError(400, `invalid type "${type}"`);
  const size = DEFAULT_SIZE[type];

  // If creating a group with `children` and no explicit bounds, auto-fit padded bounds around them
  const childIds = type === "group" && Array.isArray(input.children) ? input.children.map(String) : [];
  const childNodes = childIds.length ? c.nodes.filter((n) => childIds.includes(n.id)) : [];
  let autoBox: { x: number; y: number; w: number; h: number } | null = null;
  if (childNodes.length) {
    const padX = 32, padTop = 74, padBottom = 32;
    const minX = Math.min(...childNodes.map((n) => n.x));
    const minY = Math.min(...childNodes.map((n) => n.y));
    const maxX = Math.max(...childNodes.map((n) => n.x + n.w));
    const maxY = Math.max(...childNodes.map((n) => n.y + n.h));
    autoBox = { x: minX - padX, y: minY - padTop, w: maxX - minX + padX * 2, h: maxY - minY + padTop + padBottom };
  }

  const w = num(input.w) ?? autoBox?.w ?? size.w;
  const h = num(input.h) ?? autoBox?.h ?? size.h;
  const pos = num(input.x) !== undefined && num(input.y) !== undefined
    ? { x: num(input.x)!, y: num(input.y)! }
    : autoBox
      ? { x: autoBox.x, y: autoBox.y }
      : autoPlace(c, w);

  const subtitle = optStr(input.subtitle);
  const group = optStr(input.group);
  const color = optStr(input.color);
  const meta = optStr(input.meta);
  const parentId = optStr(input.parentId);
  const subCanvasId = optStr(input.subCanvasId);
  const node: CanvasNode = {
    id: shortId(),
    type,
    title: String(input.title ?? (type === "note" ? "Note" : type === "card" ? "Node" : type === "group" ? "Subgraph" : "Untitled")),
    content: String(input.content ?? ""),
    ...(subtitle ? { subtitle } : {}),
    ...(group ? { group } : {}),
    ...(color ? { color } : {}),
    ...(meta ? { meta } : {}),
    ...(parentId ? { parentId } : {}),
    ...(type === "group" && input.collapsed ? { collapsed: true } : {}),
    ...(subCanvasId ? { subCanvasId } : {}),
    ...(input.state !== undefined && input.state !== null ? { state: normaliseState(input.state) } : {}),
    ...pos, w, h,
    author: input.author === "user" ? "user" : "agent",
    rev: 1,
    createdAt: now(),
    updatedAt: now(),
    history: [],
  };
  if (type === "group") c.nodes.unshift(node);
  else c.nodes.push(node);

  for (const ch of childNodes) {
    if (ch.id !== node.id) {
      ch.parentId = node.id;
      ch.updatedAt = now();
    }
  }
  save(c);
  return node;
}

export function updateNode(nodeId: string, patch: Partial<CanvasNode> & { children?: string[] }): { canvas: Canvas; node: CanvasNode } {
  const { canvas, node } = findNode(nodeId);
  const title = patch.title !== undefined ? String(patch.title) : node.title;
  const content = patch.content !== undefined ? String(patch.content) : node.content;
  let metaChanged = false;
  for (const k of ["subtitle", "group", "color", "meta", "parentId", "subCanvasId"] as const) {
    if (patch[k] !== undefined) {
      const next = optStr(patch[k]);
      if (next !== node[k]) {
        if (next && !(k === "parentId" && next === node.id)) node[k] = next;
        else delete node[k];
        metaChanged = true;
      }
    }
  }
  if (typeof patch.collapsed === "boolean" && patch.collapsed !== Boolean(node.collapsed)) {
    if (patch.collapsed) node.collapsed = true;
    else delete node.collapsed;
    metaChanged = true;
  }
  if (node.type === "group" && Array.isArray(patch.children)) {
    const wanted = new Set(patch.children.map(String));
    for (const n of canvas.nodes) {
      if (n.id === node.id) continue;
      if (wanted.has(n.id)) n.parentId = node.id;
      else if (n.parentId === node.id) delete n.parentId;
    }
  }
  if (title !== node.title || content !== node.content) {
    node.history.push({ title: node.title, content: node.content, at: node.updatedAt });
    if (node.history.length > MAX_HISTORY) node.history.shift();
    node.title = title;
    node.content = content;
    node.rev++;
  } else if (metaChanged) {
    node.rev++;
  }
  for (const k of ["x", "y"] as const) if (num(patch[k]) !== undefined) node[k] = num(patch[k])!;
  for (const k of ["w", "h"] as const) if (num(patch[k]) !== undefined) node[k] = Math.max(80, num(patch[k])!);
  if (patch.state !== undefined) {
    if (patch.state === null) delete node.state;
    else node.state = normaliseState(patch.state);
  }
  node.updatedAt = now();
  save(canvas);
  return { canvas, node };
}

/** Replace (or clear, with null) a node's live app state. Does not touch content/rev/history. */
export function setNodeState(nodeId: string, state: unknown): { canvas: Canvas; node: CanvasNode } {
  const { canvas, node } = findNode(nodeId);
  if (node.type !== "html") throw new HttpError(400, `node "${nodeId}" is a ${node.type}, not an interactive html app`);
  if (state === null || state === undefined) delete node.state;
  else node.state = normaliseState(state);
  node.updatedAt = now();
  save(canvas);
  return { canvas, node };
}

// ---- shared state: one keyed store per canvas that all its UI boards read and write ----
const MAX_SHARED_KEYS = 200;
const MAX_SHARED_KEY_LENGTH = 120;
const MAX_SHARED_BYTES = 512 * 1024;

/** What one write did: the keys it set (with their new values) and the keys it removed, at revision `rev`. */
export interface SharedChange { rev: number; values: Record<string, unknown>; deleted: string[] }

function sharedKey(raw: unknown): string {
  const key = typeof raw === "string" ? raw.trim() : "";
  if (!key) throw new HttpError(400, "shared state keys must be non-empty strings");
  if (key.length > MAX_SHARED_KEY_LENGTH) throw new HttpError(400, `shared state key "${key.slice(0, 40)}…" is longer than ${MAX_SHARED_KEY_LENGTH} characters`);
  if (key === "__proto__") throw new HttpError(400, 'shared state key "__proto__" is not allowed');
  return key;
}

/** Check a whole shared map (count, keys, values, size) and return it as a clean Map. */
function cleanShared(entries: Iterable<[string, unknown]>): Map<string, unknown> {
  const out = new Map<string, unknown>();
  for (const [k, v] of entries) {
    if (v === null || v === undefined) continue;
    out.set(sharedKey(k), normaliseState(v));
  }
  if (out.size > MAX_SHARED_KEYS) throw new HttpError(413, `shared state has ${out.size} keys, limit is ${MAX_SHARED_KEYS}`);
  const bytes = JSON.stringify(Object.fromEntries(out)).length;
  if (bytes > MAX_SHARED_BYTES) {
    throw new HttpError(413, `shared state is ${Math.round(bytes / 1024)} KB, limit is ${MAX_SHARED_BYTES / 1024} KB`);
  }
  return out;
}

export function getShared(canvasId: string): { rev: number; values: Record<string, unknown> } {
  const c = getCanvas(canvasId);
  return { rev: c.sharedRev ?? 0, values: c.shared ?? {} };
}

/**
 * Write keys of a canvas's shared state: a value of null removes its key. With `replace`, every key not
 * in `values` is removed too. Keys whose value does not change are left alone; the revision bumps only
 * when something did change.
 */
export function setShared(
  canvasId: string,
  values: unknown,
  opts: { replace?: boolean } = {},
): { canvas: Canvas; change: SharedChange } {
  const c = getCanvas(canvasId);
  if (!values || typeof values !== "object" || Array.isArray(values)) {
    throw new HttpError(400, "shared state values must be an object of key → value (null removes a key)");
  }
  const patch = new Map<string, unknown>();
  for (const [k, v] of Object.entries(values)) patch.set(sharedKey(k), v);
  const current = new Map(Object.entries(c.shared ?? {}));
  const next = new Map(opts.replace ? [] : current);
  for (const [k, v] of patch) {
    if (v === null || v === undefined) next.delete(k);
    else next.set(k, v);
  }
  const clean = cleanShared(next);

  const changed: Record<string, unknown> = {};
  const deleted: string[] = [];
  for (const [k, v] of clean) {
    if (!current.has(k) || JSON.stringify(current.get(k)) !== JSON.stringify(v)) changed[k] = v;
  }
  for (const k of current.keys()) if (!clean.has(k)) deleted.push(k);

  if (Object.keys(changed).length || deleted.length) {
    c.sharedRev = (c.sharedRev ?? 0) + 1;
    if (clean.size) c.shared = Object.fromEntries(clean);
    else delete c.shared;
    save(c);
  }
  return { canvas: c, change: { rev: c.sharedRev ?? 0, values: changed, deleted } };
}

export function moveNodes(canvasId: string,moves: Array<{ id: string; x?: number; y?: number; w?: number; h?: number }>): Canvas {
  const c = getCanvas(canvasId);
  const byId = new Map(c.nodes.map((n) => [n.id, n]));
  const ts = now();
  for (const m of moves) {
    const n = byId.get(m.id);
    if (!n) continue;
    if (num(m.x) !== undefined) n.x = num(m.x)!;
    if (num(m.y) !== undefined) n.y = num(m.y)!;
    if (num(m.w) !== undefined) n.w = Math.max(80, num(m.w)!);
    if (num(m.h) !== undefined) n.h = Math.max(80, num(m.h)!);
    n.updatedAt = ts;
  }
  save(c);
  return c;
}

// ---- undo: deleted nodes are remembered (in memory) so the UI can bring them back with the same ids ----
interface DeletedNode { canvasId: string; node: CanvasNode; index: number; edges: Edge[]; children: string[] }
const MAX_DELETED = 50;
const deletedNodes = new Map<string, DeletedNode>();

export function deleteNode(nodeId: string): Canvas {
  const { canvas } = findNode(nodeId);
  const index = canvas.nodes.findIndex((n) => n.id === nodeId);
  const node = canvas.nodes[index];
  const edges = canvas.edges.filter((e) => e.from === nodeId || e.to === nodeId);
  const children = canvas.nodes.filter((n) => n.parentId === nodeId).map((n) => n.id);
  canvas.nodes = canvas.nodes.filter((n) => n.id !== nodeId);
  for (const n of canvas.nodes) {
    if (n.parentId === nodeId) delete n.parentId;
  }
  canvas.edges = canvas.edges.filter((e) => e.from !== nodeId && e.to !== nodeId);
  // Marks that were attached to this board stay where they are, as free-floating marks.
  for (const a of canvas.annotations ?? []) {
    if (a.nodeId !== nodeId) continue;
    a.ax = node.x + a.x;
    a.ay = node.y + a.y;
    delete a.nodeId;
  }
  if (canvas.layout) {
    const validIds = new Set(canvas.nodes.map((n) => n.id));
    canvas.layout = sanitizeDockLayout(canvas.layout, (nid) => (validIds.has(nid) ? nid : undefined));
  }
  save(canvas);
  deletedNodes.set(nodeId, { canvasId: canvas.id, node: structuredClone(node), index, edges: structuredClone(edges), children });
  if (deletedNodes.size > MAX_DELETED) deletedNodes.delete(deletedNodes.keys().next().value!);
  return canvas;
}

/** Re-insert a deleted node (same id, content, history, app state) together with its arrows and group membership. */
export function restoreNode(nodeId: string): { canvas: Canvas; node: CanvasNode } {
  const rec = deletedNodes.get(nodeId);
  if (!rec) throw new HttpError(404, `node "${nodeId}" is not in the undo history`);
  const canvas = getCanvas(rec.canvasId);
  if (canvas.nodes.some((n) => n.id === nodeId)) throw new HttpError(409, `node "${nodeId}" already exists`);
  deletedNodes.delete(nodeId);
  const node = structuredClone(rec.node);
  canvas.nodes.splice(Math.min(rec.index, canvas.nodes.length), 0, node);
  for (const id of rec.children) {
    const child = canvas.nodes.find((n) => n.id === id);
    if (child && !child.parentId) child.parentId = nodeId;
  }
  const ids = new Set(canvas.nodes.map((n) => n.id));
  for (const e of rec.edges) {
    if (!ids.has(e.from) || !ids.has(e.to)) continue; // the other end is gone
    if (canvas.edges.some((x) => x.id === e.id)) continue;
    canvas.edges.push(structuredClone(e));
  }
  node.updatedAt = now();
  save(canvas);
  return { canvas, node };
}

export function addEdge(from: string, to: string, label?: string): { canvas: Canvas; edge: Edge } {
  const a = findNode(from), b = findNode(to);
  if (a.canvas !== b.canvas) throw new HttpError(400, "nodes are on different canvases");
  const edge: Edge = { id: `e-${shortId()}`, from, to, ...(label ? { label: String(label) } : {}) };
  a.canvas.edges.push(edge);
  save(a.canvas);
  return { canvas: a.canvas, edge };
}

export function deleteEdge(edgeId: string): Canvas {
  for (const c of canvases.values()) {
    const i = c.edges.findIndex((e) => e.id === edgeId);
    if (i >= 0) { c.edges.splice(i, 1); save(c); return c; }
  }
  throw new HttpError(404, `edge "${edgeId}" not found`);
}

// ---- annotations ---------------------------------------------------------------
const ANNOTATION_KINDS: AnnotationKind[] = ["pin", "text", "stroke", "arrow", "rect"];
const MAX_ANNOTATIONS = 500;
const MAX_BATCHES = 20;
const MAX_POINTS = 4000;
const MAX_TEXT = 4000;

function cleanAnnotation(raw: any, mapNodeId?: (id: string) => string | undefined): Annotation | null {
  if (!raw || typeof raw !== "object" || !ANNOTATION_KINDS.includes(raw.kind)) return null;
  const nodeId = optStr(raw.nodeId);
  const mapped = nodeId ? (mapNodeId ? mapNodeId(nodeId) : nodeId) : undefined;
  const x = num(raw.x) ?? 0, y = num(raw.y) ?? 0;
  const points = Array.isArray(raw.points) ? raw.points.slice(0, MAX_POINTS).map((p) => num(p) ?? 0) : [];
  const created = typeof raw.createdAt === "string" ? raw.createdAt : now();
  return {
    id: optStr(raw.id) ?? `a-${shortId()}`,
    kind: raw.kind,
    text: String(raw.text ?? "").slice(0, MAX_TEXT),
    ...(mapped ? { nodeId: mapped } : {}),
    x, y,
    ax: num(raw.ax) ?? x,
    ay: num(raw.ay) ?? y,
    w: Math.max(0, num(raw.w) ?? 0),
    h: Math.max(0, num(raw.h) ?? 0),
    dx: num(raw.dx) ?? 0,
    dy: num(raw.dy) ?? 0,
    points,
    // Only a hex or a plain colour name: the value lands in style attributes of the page.
    color: /^(#[0-9a-f]{3,8}|[a-z]{3,20})$/i.test(optStr(raw.color) ?? "") ? optStr(raw.color)! : "#e05a5a",
    status: raw.status === "sent" || raw.status === "resolved" ? raw.status : "open",
    reply: String(raw.reply ?? "").slice(0, MAX_TEXT),
    createdAt: created,
    updatedAt: typeof raw.updatedAt === "string" ? raw.updatedAt : created,
  };
}

function findAnnotation(id: string): { canvas: Canvas; annotation: Annotation } {
  for (const canvas of canvases.values()) {
    const annotation = canvas.annotations?.find((a) => a.id === id);
    if (annotation) return { canvas, annotation };
  }
  throw new HttpError(404, `annotation "${id}" not found`);
}

/** Annotations of one canvas (or of all), newest last. status: open | sent | resolved | active (open + sent). */
export function listAnnotations(canvasId?: string, status?: string) {
  const list = canvasId ? [getCanvas(canvasId)] : [...canvases.values()];
  return list.flatMap((c) =>
    (c.annotations ?? [])
      .filter((a) => !status || status === "all" || (status === "active" ? a.status !== "resolved" : a.status === status))
      .map((a) => ({ ...a, canvasId: c.id, canvasName: c.name })),
  );
}

export function addAnnotation(canvasId: string, input: Partial<Annotation>): Annotation {
  const c = getCanvas(canvasId);
  const a = cleanAnnotation(input);
  if (!a) throw new HttpError(400, `kind must be one of ${ANNOTATION_KINDS.join(", ")}`);
  a.id = `a-${shortId()}`;
  a.createdAt = a.updatedAt = now();
  if (a.nodeId && !c.nodes.some((n) => n.id === a.nodeId)) delete a.nodeId;
  c.annotations = [...(c.annotations ?? []), a].slice(-MAX_ANNOTATIONS);
  save(c);
  return a;
}

export function updateAnnotation(id: string, patch: Partial<Annotation>): { canvas: Canvas; annotation: Annotation } {
  const { canvas, annotation } = findAnnotation(id);
  const merged = cleanAnnotation({ ...annotation, ...patch, id: annotation.id, kind: annotation.kind });
  if (!merged) throw new HttpError(400, "invalid annotation");
  merged.createdAt = annotation.createdAt;
  merged.updatedAt = now();
  if (merged.nodeId && !canvas.nodes.some((n) => n.id === merged.nodeId)) delete merged.nodeId;
  canvas.annotations = (canvas.annotations ?? []).map((a) => (a.id === id ? merged : a));
  save(canvas);
  return { canvas, annotation: merged };
}

export function deleteAnnotation(id: string): { canvas: Canvas; annotation: Annotation } {
  const { canvas, annotation } = findAnnotation(id);
  canvas.annotations = (canvas.annotations ?? []).filter((a) => a.id !== id);
  save(canvas);
  return { canvas, annotation };
}

/** Mark annotations as sent to the agent and record the batch. ids omitted = everything still open. */
export function sendAnnotations(canvasId: string, ids?: string[], message?: string): { canvas: Canvas; batch: AnnotationBatch; annotations: Annotation[] } {
  const c = getCanvas(canvasId);
  const wanted = ids?.length ? new Set(ids.map(String)) : null;
  const list = (c.annotations ?? []).filter((a) => a.status !== "resolved" && (wanted ? wanted.has(a.id) : a.status === "open"));
  if (!list.length) throw new HttpError(400, "there is nothing to send");
  for (const a of list) { a.status = "sent"; a.updatedAt = now(); }
  const batch: AnnotationBatch = {
    id: `b-${shortId()}`,
    annotationIds: list.map((a) => a.id),
    message: String(message ?? "").slice(0, MAX_TEXT),
    at: now(),
  };
  c.annotationBatches = [...(c.annotationBatches ?? []), batch].slice(-MAX_BATCHES);
  save(c);
  return { canvas: c, batch, annotations: list };
}

// ---- UML model -------------------------------------------------------------------
const UML_RELATIONS: UmlRelationKind[] = ["association", "inheritance", "realization", "composition", "aggregation", "dependency"];
const UML_FRAGMENTS = ["alt", "loop", "opt", "par"];
export const EMPTY_UML: UmlModel = { classes: [], relations: [], states: [], transitions: [], sequences: [] };

/** "name: type", "+ name: type", "static name: type" or { name, type, visibility, static } */
const IDENT = /^([A-Za-z_$][\w$]*)\s*(\?)?$/;

/** Split at commas that are not inside <…>, (…), […] or {…} — so "m: Map<string, number>" stays whole. */
function splitTopLevel(text: string): string[] {
  const out: string[] = [];
  let depth = 0, cur = "";
  for (const ch of text) {
    if ("<([{".includes(ch)) depth++;
    else if (">)]}".includes(ch)) depth = Math.max(0, depth - 1);
    if (ch === "," && depth === 0) { out.push(cur); cur = ""; continue; }
    cur += ch;
  }
  if (cur.trim()) out.push(cur);
  return out.map((x) => x.trim()).filter(Boolean);
}

/**
 * "+ id: string", "- static count: number", "name?: string" (optional), "x, y: number" (several at once),
 * or { name, type, visibility, static, optional }. Returns null when the line can't be read.
 */
function parseAttribute(raw: unknown): UmlAttribute[] | null {
  if (typeof raw === "string") {
    const m = /^\s*([+\-#~])?\s*(static\s+)?([^:]+?)\s*(?::\s*(.+))?$/.exec(raw);
    if (!m) return null;
    const names = splitTopLevel(m[3]).map((n) => IDENT.exec(n));
    if (!names.length || names.some((n) => !n)) return null;
    const type = (m[4] ?? "any").trim();
    return names.map((n) => ({
      name: n![1], type, visibility: m[1] ?? "+", isStatic: Boolean(m[2]),
      ...(n![2] ? { optional: true } : {}),
    }));
  }
  if (raw && typeof raw === "object") {
    const o = raw as any;
    const name = optStr(o.name);
    if (!name) return null;
    return [{
      name, type: optStr(o.type) ?? "any", visibility: optStr(o.visibility) ?? "+", isStatic: Boolean(o.static ?? o.isStatic),
      ...(o.optional ? { optional: true } : {}),
    }];
  }
  return null;
}

function parseParam(p: unknown): UmlParam | null {
  if (typeof p === "string") {
    const cut = p.indexOf(":");
    const n = IDENT.exec((cut < 0 ? p : p.slice(0, cut)).trim());
    if (!n) return null;
    return { name: n[1], type: cut < 0 ? "any" : p.slice(cut + 1).trim() || "any", ...(n[2] ? { optional: true } : {}) };
  }
  const o = (p ?? {}) as any;
  const name = optStr(o.name);
  return name ? { name, type: optStr(o.type) ?? "any", ...(o.optional ? { optional: true } : {}) } : null;
}

/** "place(item: Item, qty?: number): Order", "+ place(): void", "abstract run()" or { name, params, returns, visibility, abstract, static } */
function parseOperation(raw: unknown): UmlOperation | null {
  const params = (list: unknown[]): UmlParam[] | null => {
    const out = list.map(parseParam);
    return out.some((x) => !x) ? null : (out as UmlParam[]);
  };
  if (typeof raw === "string") {
    const head = raw.slice(0, Math.max(0, raw.indexOf("(")));
    const m = /^\s*([+\-#~])?\s*([A-Za-z_$][\w$]*)\s*\((.*)\)\s*(?::\s*(.+))?$/.exec(raw.replace(/\b(static|abstract)\b/g, "").replace(/^\s+/, ""));
    if (!m) return null;
    const ps = params(splitTopLevel(m[3]));
    if (!ps) return null;
    return {
      name: m[2], params: ps, returns: (m[4] ?? "void").trim(),
      visibility: m[1] ?? "+", isAbstract: /\babstract\b/.test(head), isStatic: /\bstatic\b/.test(head),
    };
  }
  if (raw && typeof raw === "object") {
    const o = raw as any;
    const name = optStr(o.name);
    if (!name) return null;
    const ps = params(Array.isArray(o.params) ? o.params : []);
    if (!ps) return null;
    return {
      name, params: ps, returns: optStr(o.returns ?? o.return) ?? "void",
      visibility: optStr(o.visibility) ?? "+", isAbstract: Boolean(o.abstract ?? o.isAbstract), isStatic: Boolean(o.static ?? o.isStatic),
    };
  }
  return null;
}

/** Parse attribute and operation lists, keeping the lines that could not be read so the caller can say so. */
function parseMembers(attrs: unknown[], ops: unknown[]) {
  const rejected: string[] = [];
  const show = (x: unknown) => (typeof x === "string" ? x : JSON.stringify(x));
  const attributes = attrs.flatMap((a) => parseAttribute(a) ?? (rejected.push(show(a)), []));
  const operations = ops.flatMap((o) => { const op = parseOperation(o); if (!op) rejected.push(show(o)); return op ? [op] : []; });
  return { attributes, operations, rejected };
}

function cleanUml(raw: unknown): UmlModel {
  const src = (raw && typeof raw === "object" ? raw : {}) as any;
  const m: UmlModel = structuredClone(EMPTY_UML);
  for (const c of Array.isArray(src.classes) ? src.classes : []) {
    if (!c || typeof c !== "object" || !optStr(c.name)) continue;
    m.classes.push({
      id: optStr(c.id) ?? `c-${shortId()}`,
      kind: c.kind === "interface" || c.kind === "enum" ? c.kind : "class",
      name: String(c.name),
      ...(optStr(c.stereotype) ? { stereotype: optStr(c.stereotype) } : {}),
      ...(({ attributes, operations }) => ({ attributes, operations }))(
        parseMembers(Array.isArray(c.attributes) ? c.attributes : [], Array.isArray(c.operations) ? c.operations : [])),
      values: (Array.isArray(c.values) ? c.values : []).map(String),
      x: num(c.x) ?? 0, y: num(c.y) ?? 0,
    });
  }
  const classIds = new Set(m.classes.map((c) => c.id));
  for (const r of Array.isArray(src.relations) ? src.relations : []) {
    if (!r || !UML_RELATIONS.includes(r.kind) || !classIds.has(r.from) || !classIds.has(r.to)) continue;
    m.relations.push({
      id: optStr(r.id) ?? `r-${shortId()}`, kind: r.kind, from: r.from, to: r.to,
      ...(optStr(r.name) ? { name: optStr(r.name) } : {}),
      ...(optStr(r.fromMult) ? { fromMult: optStr(r.fromMult) } : {}),
      ...(optStr(r.toMult) ? { toMult: optStr(r.toMult) } : {}),
      ...(optStr(r.fromRole) ? { fromRole: optStr(r.fromRole) } : {}),
      ...(optStr(r.toRole) ? { toRole: optStr(r.toRole) } : {}),
    });
  }
  for (const s of Array.isArray(src.states) ? src.states : []) {
    if (!s || !optStr(s.name)) continue;
    m.states.push({
      id: optStr(s.id) ?? `s-${shortId()}`, name: String(s.name),
      ...(s.classId && classIds.has(s.classId) ? { classId: s.classId } : {}),
      ...(optStr(s.entry) ? { entry: optStr(s.entry) } : {}),
      ...(optStr(s.exit) ? { exit: optStr(s.exit) } : {}),
      ...(optStr(s.do) ? { do: optStr(s.do) } : {}),
      initial: Boolean(s.initial), final: Boolean(s.final),
      x: num(s.x) ?? 0, y: num(s.y) ?? 0,
    });
  }
  const stateIds = new Set(m.states.map((s) => s.id));
  for (const t of Array.isArray(src.transitions) ? src.transitions : []) {
    if (!t || !stateIds.has(t.from) || !stateIds.has(t.to)) continue;
    m.transitions.push({
      id: optStr(t.id) ?? `t-${shortId()}`, from: t.from, to: t.to,
      ...(optStr(t.event) ? { event: optStr(t.event) } : {}),
      ...(optStr(t.guard) ? { guard: optStr(t.guard) } : {}),
      ...(optStr(t.action) ? { action: optStr(t.action) } : {}),
    });
  }
  for (const q of Array.isArray(src.sequences) ? src.sequences : []) {
    if (!q || !optStr(q.name)) continue;
    const lifelines = (Array.isArray(q.lifelines) ? q.lifelines : []).map((l: any) => {
      const name = typeof l === "string" ? l : optStr(l?.name);
      if (!name) return null;
      const classId = typeof l === "object" && l?.classId && classIds.has(l.classId) ? l.classId : undefined;
      return { id: optStr(l?.id) ?? `l-${shortId()}`, name, ...(classId ? { classId } : {}) } as UmlLifeline;
    }).filter((l): l is UmlLifeline => Boolean(l));
    const lifelineIds = new Set(lifelines.map((l) => l.id));
    const messages = (Array.isArray(q.messages) ? q.messages : [])
      .filter((x: any) => x && lifelineIds.has(x.from) && lifelineIds.has(x.to) && optStr(x.name))
      .map((x: any) => ({
        id: optStr(x.id) ?? `m-${shortId()}`, from: x.from, to: x.to, name: String(x.name),
        kind: x.kind === "async" || x.kind === "return" ? x.kind : "sync",
      })) as UmlMessage[];
    const fragments = (Array.isArray(q.fragments) ? q.fragments : [])
      .filter((f: any) => f && UML_FRAGMENTS.includes(f.kind) && Number.isInteger(f.from) && Number.isInteger(f.to))
      .map((f: any) => ({ id: optStr(f.id) ?? `f-${shortId()}`, kind: f.kind, guard: String(f.guard ?? ""), from: f.from, to: f.to })) as UmlFragment[];
    m.sequences.push({ id: optStr(q.id) ?? `q-${shortId()}`, name: String(q.name), lifelines, messages, fragments });
  }
  return m;
}

function umlOf(c: Canvas): UmlModel {
  if (!c.uml) c.uml = structuredClone(EMPTY_UML);
  return c.uml;
}

export function getUml(canvasId: string): UmlModel {
  return umlOf(getCanvas(canvasId));
}

export function setUml(canvasId: string, raw: unknown): UmlModel {
  const c = getCanvas(canvasId);
  c.uml = cleanUml(raw);
  save(c);
  return c.uml;
}

const findClass = (m: UmlModel, ref: unknown) => {
  const r = String(ref ?? "").trim().toLowerCase();
  return m.classes.find((c) => c.id === ref || c.name.toLowerCase() === r);
};
const findState = (m: UmlModel, ref: unknown) => {
  const r = String(ref ?? "").trim().toLowerCase();
  return m.states.find((s) => s.id === ref || s.name.toLowerCase() === r);
};
const findSequence = (m: UmlModel, ref: unknown) => {
  const r = String(ref ?? "").trim().toLowerCase();
  return m.sequences.find((q) => q.id === ref || q.name.toLowerCase() === r);
};

/** Create a class, or replace the one with the same name. Attributes/operations are strings or objects. */
export function umlDefineClass(canvasId: string, input: any): { canvas: Canvas; cls: UmlClass; created: boolean; rejected: string[] } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const name = optStr(input?.name);
  if (!name) throw new HttpError(400, "name is required");
  const existing = m.classes.find((x) => x.id === input.id || x.name.toLowerCase() === name.toLowerCase());
  const members = parseMembers(
    Array.isArray(input.attributes) ? input.attributes : existing?.attributes ?? [],
    Array.isArray(input.operations) ? input.operations : existing?.operations ?? [],
  );
  const cls: UmlClass = {
    id: existing?.id ?? `c-${shortId()}`,
    kind: input.kind === "interface" || input.kind === "enum" ? input.kind : existing?.kind ?? "class",
    name,
    ...((input.stereotype === undefined ? existing?.stereotype : optStr(input.stereotype))
      ? { stereotype: input.stereotype === undefined ? existing!.stereotype : optStr(input.stereotype) } : {}),
    attributes: members.attributes,
    operations: members.operations,
    values: (Array.isArray(input.values) ? input.values : existing?.values ?? []).map(String),
    x: num(input.x) ?? existing?.x ?? 0,
    y: num(input.y) ?? existing?.y ?? 0,
  };
  if (existing) {
    m.classes[m.classes.indexOf(existing)] = cls;
  } else {
    const i = m.classes.length; // next cell of a 3-column grid
    if (num(input.x) === undefined) cls.x = (i % 3) * 300;
    if (num(input.y) === undefined) cls.y = Math.floor(i / 3) * 240;
    m.classes.push(cls);
  }
  save(c);
  return { canvas: c, cls, created: !existing, rejected: members.rejected };
}

/** Remove a class together with its relations and the state machine that belongs to it. */
export function umlRemoveClass(canvasId: string, ref: string): { canvas: Canvas; removed: UmlClass } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const cls = findClass(m, ref);
  if (!cls) throw new HttpError(404, `class "${ref}" not found`);
  const stateIds = new Set(m.states.filter((s) => s.classId === cls.id).map((s) => s.id));
  m.classes = m.classes.filter((x) => x.id !== cls.id);
  m.relations = m.relations.filter((r) => r.from !== cls.id && r.to !== cls.id);
  m.states = m.states.filter((s) => s.classId !== cls.id);
  m.transitions = m.transitions.filter((t) => !stateIds.has(t.from) && !stateIds.has(t.to));
  for (const q of m.sequences) for (const l of q.lifelines) if (l.classId === cls.id) delete l.classId;
  save(c);
  return { canvas: c, removed: cls };
}

export function umlRelate(canvasId: string, input: any): { canvas: Canvas; relation: UmlRelation; created: boolean } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const kind: UmlRelationKind = UML_RELATIONS.includes(input?.kind) ? input.kind : "association";
  const from = findClass(m, input?.from), to = findClass(m, input?.to);
  if (!from || !to) throw new HttpError(400, `unknown class "${!from ? input?.from : input?.to}"`);
  const dup = m.relations.find((r) => r.from === from.id && r.to === to.id && r.kind === kind);
  const relation: UmlRelation = {
    id: dup?.id ?? `r-${shortId()}`, kind, from: from.id, to: to.id,
    ...(optStr(input.name) ? { name: optStr(input.name) } : {}),
    ...(optStr(input.fromMult ?? input.from_mult) ? { fromMult: optStr(input.fromMult ?? input.from_mult) } : {}),
    ...(optStr(input.toMult ?? input.to_mult) ? { toMult: optStr(input.toMult ?? input.to_mult) } : {}),
    ...(optStr(input.fromRole ?? input.from_role) ? { fromRole: optStr(input.fromRole ?? input.from_role) } : {}),
    ...(optStr(input.toRole ?? input.to_role) ? { toRole: optStr(input.toRole ?? input.to_role) } : {}),
  };
  if (dup) m.relations[m.relations.indexOf(dup)] = relation;
  else m.relations.push(relation);
  save(c);
  return { canvas: c, relation, created: !dup };
}

export function umlUnrelate(canvasId: string, id: string): { canvas: Canvas; removed: UmlRelation } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const relation = m.relations.find((r) => r.id === id);
  if (!relation) throw new HttpError(404, `relation "${id}" not found`);
  m.relations = m.relations.filter((r) => r.id !== id);
  save(c);
  return { canvas: c, removed: relation };
}

export function umlAddState(canvasId: string, input: any): { canvas: Canvas; state: UmlState } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const name = optStr(input?.name);
  if (!name) throw new HttpError(400, "name is required");
  let classId: string | undefined;
  const classRef = optStr(input.class ?? input.class_id);
  if (classRef) {
    const cls = findClass(m, classRef);
    if (!cls) throw new HttpError(400, `unknown class "${classRef}"`);
    classId = cls.id;
  }
  const machine = m.states.filter((s) => (s.classId ?? "") === (classId ?? ""));
  if (machine.some((s) => s.name.toLowerCase() === name.toLowerCase())) throw new HttpError(409, `state "${name}" already exists in this state machine`);
  const i = machine.length;
  const state: UmlState = {
    id: `s-${shortId()}`, name, ...(classId ? { classId } : {}),
    ...(optStr(input.entry) ? { entry: optStr(input.entry) } : {}),
    ...(optStr(input.exit) ? { exit: optStr(input.exit) } : {}),
    ...(optStr(input.do) ? { do: optStr(input.do) } : {}),
    initial: Boolean(input.initial), final: Boolean(input.final),
    x: num(input.x) ?? (i % 4) * 340,
    y: num(input.y) ?? Math.floor(i / 4) * 160,
  };
  if (state.initial) for (const s of machine) s.initial = false; // one initial state per machine
  m.states.push(state);
  save(c);
  return { canvas: c, state };
}

export function umlAddTransition(canvasId: string, input: any): { canvas: Canvas; transition: UmlTransition } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const from = findState(m, input?.from), to = findState(m, input?.to);
  if (!from || !to) throw new HttpError(400, `unknown state "${!from ? input?.from : input?.to}"`);
  if ((from.classId ?? "") !== (to.classId ?? "")) throw new HttpError(400, "those states belong to different state machines");
  const transition: UmlTransition = {
    id: `t-${shortId()}`, from: from.id, to: to.id,
    ...(optStr(input.event) ? { event: optStr(input.event) } : {}),
    ...(optStr(input.guard) ? { guard: optStr(input.guard) } : {}),
    ...(optStr(input.action) ? { action: optStr(input.action) } : {}),
  };
  m.transitions.push(transition);
  save(c);
  return { canvas: c, transition };
}

export function umlAddSequence(canvasId: string, input: any): { canvas: Canvas; sequence: UmlSequence; created: boolean } {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const name = optStr(input?.name);
  if (!name) throw new HttpError(400, "name is required");
  const wanted = (Array.isArray(input.lifelines) ? input.lifelines : []).map((l: any) => {
    if (typeof l === "string") return { name: l, classId: undefined as string | undefined };
    const classRef = optStr(l?.class ?? l?.class_id);
    return { name: optStr(l?.name) ?? "", classId: classRef ? findClass(m, classRef)?.id : undefined };
  }).filter((l: any) => l.name);
  if (!wanted.length) throw new HttpError(400, "lifelines are required");
  let sequence = findSequence(m, name);
  const created = !sequence;
  if (!sequence) {
    sequence = { id: `q-${shortId()}`, name, lifelines: [], messages: [], fragments: [] };
    m.sequences.push(sequence);
  }
  for (const w of wanted) {
    if (sequence.lifelines.some((l) => l.name.toLowerCase() === w.name.toLowerCase())) continue;
    sequence.lifelines.push({ id: `l-${shortId()}`, name: w.name, ...(w.classId ? { classId: w.classId } : {}) });
  }
  save(c);
  return { canvas: c, sequence, created };
}

function sequenceOrThrow(m: UmlModel, ref: unknown): UmlSequence {
  const q = findSequence(m, ref);
  if (!q) throw new HttpError(404, `sequence "${ref}" not found`);
  return q;
}

export function umlAddMessage(canvasId: string, seqRef: string, input: any): { canvas: Canvas; sequence: UmlSequence; message: UmlMessage } {
  const c = getCanvas(canvasId);
  const sequence = sequenceOrThrow(umlOf(c), seqRef);
  const lifeline = (ref: unknown) => {
    const r = String(ref ?? "").trim().toLowerCase();
    const l = sequence.lifelines.find((x) => x.id === ref || x.name.toLowerCase() === r);
    if (!l) throw new HttpError(400, `unknown lifeline "${ref}" in sequence "${sequence.name}"`);
    return l;
  };
  const name = optStr(input?.name);
  if (!name) throw new HttpError(400, "name is required");
  const message: UmlMessage = {
    id: `m-${shortId()}`, from: lifeline(input.from).id, to: lifeline(input.to).id, name,
    kind: input.kind === "async" || input.kind === "return" ? input.kind : "sync",
  };
  sequence.messages.push(message);
  save(c);
  return { canvas: c, sequence, message };
}

/** A combined fragment over a range of messages (0-based indexes, inclusive). */
export function umlAddFragment(canvasId: string, seqRef: string, input: any): { canvas: Canvas; sequence: UmlSequence; fragment: UmlFragment } {
  const c = getCanvas(canvasId);
  const sequence = sequenceOrThrow(umlOf(c), seqRef);
  const kind = UML_FRAGMENTS.includes(input?.kind) ? input.kind : "alt";
  const from = Number(input?.from), to = Number(input?.to);
  if (!Number.isInteger(from) || !Number.isInteger(to) || from < 0 || to < from || to >= sequence.messages.length) {
    throw new HttpError(400, `from/to must be message indexes with 0 <= from <= to < ${sequence.messages.length}`);
  }
  const fragment: UmlFragment = { id: `f-${shortId()}`, kind, guard: String(input.guard ?? ""), from, to };
  sequence.fragments.push(fragment);
  save(c);
  return { canvas: c, sequence, fragment };
}

/** Move class or state boxes (the user's drag on the diagram). */
export const UML_REMOVABLE = ["class", "relation", "state", "transition", "sequence", "message", "fragment"] as const;
export type UmlRemovable = (typeof UML_REMOVABLE)[number];

/**
 * Remove one element of a UML model, and what can't exist without it: a class takes its relations and state
 * machine, a state its transitions, a sequence its messages. Removing a message keeps the fragments around
 * it pointing at the same messages. Classes, states and sequences can be named; the rest go by id.
 */
export function umlRemove(canvasId: string, kind: string, ref: string): { canvas: Canvas; removed: string } {
  if (!UML_REMOVABLE.includes(kind as UmlRemovable)) {
    throw new HttpError(400, `kind must be one of ${UML_REMOVABLE.join(", ")}`);
  }
  if (kind === "class") {
    const { canvas, removed } = umlRemoveClass(canvasId, ref);
    return { canvas, removed: `class "${removed.name}"` };
  }
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  const notFound = () => new HttpError(404, `${kind} "${ref}" not found`);
  let removed: string;
  if (kind === "relation") {
    const r = m.relations.find((x) => x.id === ref);
    if (!r) throw notFound();
    m.relations = m.relations.filter((x) => x !== r);
    removed = `${r.kind} ${r.id}`;
  } else if (kind === "state") {
    const st = findState(m, ref);
    if (!st) throw notFound();
    m.states = m.states.filter((x) => x !== st);
    const before = m.transitions.length;
    m.transitions = m.transitions.filter((t) => t.from !== st.id && t.to !== st.id);
    removed = `state "${st.name}"${before - m.transitions.length ? ` and ${before - m.transitions.length} transition(s)` : ""}`;
  } else if (kind === "transition") {
    const t = m.transitions.find((x) => x.id === ref);
    if (!t) throw notFound();
    m.transitions = m.transitions.filter((x) => x !== t);
    removed = `transition ${t.id}${t.event ? ` (${t.event})` : ""}`;
  } else if (kind === "sequence") {
    const q = findSequence(m, ref);
    if (!q) throw notFound();
    m.sequences = m.sequences.filter((x) => x !== q);
    removed = `sequence "${q.name}"`;
  } else if (kind === "message") {
    const q = m.sequences.find((x) => x.messages.some((msg) => msg.id === ref));
    if (!q) throw notFound();
    const i = q.messages.findIndex((msg) => msg.id === ref);
    const [msg] = q.messages.splice(i, 1);
    q.fragments = q.fragments
      .map((f) => ({ ...f, from: f.from > i ? f.from - 1 : f.from, to: f.to >= i ? f.to - 1 : f.to }))
      .filter((f) => f.to >= f.from && f.from < q.messages.length);
    removed = `message "${msg.name}" of "${q.name}"`;
  } else {
    const q = m.sequences.find((x) => x.fragments.some((f) => f.id === ref));
    if (!q) throw notFound();
    const f = q.fragments.find((x) => x.id === ref)!;
    q.fragments = q.fragments.filter((x) => x !== f);
    removed = `${f.kind} fragment of "${q.name}"`;
  }
  save(c);
  return { canvas: c, removed };
}

export function umlMove(canvasId: string, moves:Array<{ kind: string; id: string; x: number; y: number }>): Canvas {
  const c = getCanvas(canvasId);
  const m = umlOf(c);
  for (const mv of Array.isArray(moves) ? moves : []) {
    const list = mv.kind === "state" ? m.states : mv.kind === "class" ? m.classes : [];
    const item = list.find((x) => x.id === mv.id);
    if (!item) continue;
    if (num(mv.x) !== undefined) item.x = num(mv.x)!;
    if (num(mv.y) !== undefined) item.y = num(mv.y)!;
  }
  save(c);
  return c;
}
