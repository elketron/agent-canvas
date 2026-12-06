// Test data for the browser checks, created through the public API.
import { api } from "./harness";

const page = (text: string) => `<!doctype html><html><head><meta charset="utf-8"><style>
body{margin:0;height:100vh;display:grid;place-items:center;font:600 28px system-ui;background:#101014;color:#e8e6df}
</style></head><body>${text}</body></html>`;

export interface FocusIds { canvas: string; other: string; a: string; b: string; e: string; n: string; d: string; x: string }

/** A board canvas with five boards laid out in two rows, plus a second canvas with one board. */
export async function seedFocus(base: string): Promise<FocusIds> {
  const canvas = await api(base, "POST", "/api/canvases", { name: "Focus Test", mode: "board" });
  const mk = (type: string, title: string, content: string, x: number, y: number, w: number, h: number) =>
    api(base, "POST", `/api/canvases/${canvas.id}/nodes`, { type, title, content, x, y, w, h });

  const a = await mk("html", "Login screen", page("Login screen"), 0, 0, 960, 640);
  const b = await mk("html", "Dashboard", page("Dashboard"), 1100, 0, 960, 640);
  const e = await mk("html", "Settings", page("Settings"), 2200, 0, 960, 640);
  const n = await mk("note", "Notes", "Remember to check the empty state.", 0, 760, 300, 220);
  const d = await mk("diagram", "Flow", "flowchart LR\n  A[Client] --> B[API]\n  B --> C[(DB)]", 420, 760, 720, 480);
  await api(base, "POST", "/api/canvases/_/edges", { from: a.id, to: b.id, label: "sign in" });
  await api(base, "POST", "/api/canvases/_/edges", { from: b.id, to: e.id, label: "open settings" });

  const other = await api(base, "POST", "/api/canvases", { name: "Focus Other", mode: "board" });
  const x = await api(base, "POST", `/api/canvases/${other.id}/nodes`, {
    type: "html", title: "Checkout", content: page("Checkout"), x: 0, y: 0, w: 960, h: 640,
  });

  return { canvas: canvas.id, other: other.id, a: a.id, b: b.id, e: e.id, n: n.id, d: d.id, x: x.id };
}

export interface ModesIds { diagram: string; sub: string; c1: string; c2: string; c3: string; ui: string; one: string; two: string; note: string }

/** A diagram canvas (cards, a group, a drill-down sub-canvas) and a UI canvas (two apps and a note). */
export async function seedModes(base: string): Promise<ModesIds> {
  const diagram = await api(base, "POST", "/api/canvases", { name: "Smoke Diagram", mode: "diagram" });
  await api(base, "PATCH", `/api/canvases/${diagram.id}`, { mode: "diagram" });
  const sub = await api(base, "POST", "/api/canvases", { name: "Smoke Sub", mode: "diagram", parentCanvasId: diagram.id });
  const card = (title: string, x: number, y: number, extra: Record<string, unknown> = {}) =>
    api(base, "POST", `/api/canvases/${diagram.id}/nodes`, {
      type: "card", title, subtitle: `${title} role`, group: "Server", x, y, w: 260, h: 118, ...extra,
    });
  const c1 = await card("API", 0, 0);
  const c2 = await card("Store", 420, 0);
  const c3 = await card("Deep", 0, 260, { subCanvasId: sub.id });
  await api(base, "POST", `/api/canvases/${diagram.id}/nodes`, {
    type: "group", title: "Backend", x: -40, y: -70, w: 800, h: 240, children: [c1.id, c2.id],
  });
  await api(base, "POST", "/api/canvases/_/edges", { from: c1.id, to: c2.id, label: "writes" });

  const ui = await api(base, "POST", "/api/canvases", { name: "Smoke UI", mode: "ui" });
  await api(base, "PATCH", `/api/canvases/${ui.id}`, { mode: "ui" });
  const app = (title: string) => api(base, "POST", `/api/canvases/${ui.id}/nodes`, { type: "html", title, content: page(`Board ${title}`), x: 0, y: 0 });
  const one = await app("One");
  const two = await app("Two");
  const note = await api(base, "POST", `/api/canvases/${ui.id}/nodes`, {
    type: "note", title: "Notes", content: "A note docked next to the apps.", x: 0, y: 0,
  });

  return { diagram: diagram.id, sub: sub.id, c1: c1.id, c2: c2.id, c3: c3.id, ui: ui.id, one: one.id, two: two.id, note: note.id };
}

export interface UmlIds { canvas: string; entity: string; order: string; line: string; status: string }

/** A UML canvas: four classes with relations, a state machine for Order, and a Checkout sequence. */
export async function seedUml(base: string): Promise<UmlIds> {
  const canvas = await api(base, "POST", "/api/canvases", { name: "UML Test", mode: "uml" });
  const post = (path: string, body: unknown) => api(base, "POST", `/api/canvases/${canvas.id}/uml/${path}`, body);
  const entity = await post("classes", { name: "Entity", kind: "interface", operations: ["id(): string"] });
  const order = await post("classes", {
    name: "Order", stereotype: "abstract", attributes: ["+ id: string", "- note: string"],
    operations: ["place(item: Item, qty: number): Order", "abstract validate(): void"],
  });
  const line = await post("classes", { name: "OrderLine", attributes: ["sku: string", "qty: number"] });
  const status = await post("classes", { name: "OrderStatus", kind: "enum", values: ["Draft", "Placed"] });
  await post("relations", { from: "Order", to: "OrderLine", kind: "composition", to_mult: "0..*", to_role: "lines" });
  await post("relations", { from: "Order", to: "Entity", kind: "inheritance" });
  await post("relations", { from: "Order", to: "OrderStatus", kind: "association", to_mult: "1", name: "has" });
  await post("states", { name: "Draft", class: "Order", initial: true, entry: "init()" });
  await post("states", { name: "Placed", class: "Order", final: true });
  await post("transitions", { from: "Draft", to: "Placed", event: "place", guard: "valid", action: "save()" });
  await post("sequences", { name: "Checkout", lifelines: ["Client", { name: "Order", class: "Order" }] });
  await post("sequences/Checkout/messages", { from: "Client", to: "Order", name: "place(cart)" });
  await post("sequences/Checkout/messages", { from: "Order", to: "Client", name: "order", kind: "return" });
  await post("sequences/Checkout/fragments", { kind: "alt", guard: "ok", from: 0, to: 1 });
  return { canvas: canvas.id, entity: entity.id, order: order.id, line: line.id, status: status.id };
}
