import { describe, expect, test } from "bun:test";
import * as store from "../src/store";

describe("store", () => {
  test("creates canvases with unique slugs and places nodes automatically", () => {
    const a = store.createCanvas("Store Test");
    const b = store.createCanvas("Store Test");
    expect(a.id).toBe("store-test");
    expect(b.id).toBe("store-test-2");

    const first = store.addNode(a.id, { type: "note", content: "one", author: "user" });
    const second = store.addNode(a.id, { type: "note", content: "two" });
    expect(first.author).toBe("user");
    expect(second.x).toBeGreaterThan(first.x);
    expect(store.getCanvas(a.id).nodes).toHaveLength(2);
  });

  test("keeps previous content as a version and bumps rev", () => {
    const canvas = store.createCanvas("Version Test");
    const node = store.addNode(canvas.id, { type: "note", content: "v1" });
    const { node: updated } = store.updateNode(node.id, { content: "v2", title: "Renamed" });

    expect(updated.rev).toBe(2);
    expect(updated.history).toHaveLength(1);
    expect(updated.history[0]).toMatchObject({ title: "Note", content: "v1" });
  });

  test("rejects app state on non-html nodes and caps oversized state", () => {
    const canvas = store.createCanvas("State Test");
    const note = store.addNode(canvas.id, { type: "note", content: "hi" });
    expect(() => store.setNodeState(note.id, { ok: true })).toThrow(/not an interactive html app/);

    const app = store.addNode(canvas.id, { type: "html", content: "<html></html>" });
    expect(() => store.setNodeState(app.id, { blob: "x".repeat(200 * 1024) })).toThrow(/limit is 128 KB/);
    expect(store.setNodeState(app.id, { ok: true }).node.state).toEqual({ ok: true });
  });

  test("connects nodes on the same canvas only", () => {
    const a = store.createCanvas("Edge A");
    const b = store.createCanvas("Edge B");
    const na = store.addNode(a.id, { type: "note", content: "a" });
    const nb = store.addNode(b.id, { type: "note", content: "b" });
    expect(() => store.addEdge(na.id, nb.id)).toThrow(/different canvases/);

    const other = store.addNode(a.id, { type: "note", content: "c" });
    const { edge } = store.addEdge(na.id, other.id, "next");
    expect(store.getCanvas(a.id).edges).toContainEqual({ id: edge.id, from: na.id, to: other.id, label: "next" });
  });

  test("restores a deleted node with the same id, content, arrows and group", () => {
    const canvas = store.createCanvas("Restore Test");
    const a = store.addNode(canvas.id, { type: "card", title: "A", content: "details", x: 10, y: 20 });
    const b = store.addNode(canvas.id, { type: "card", title: "B", x: 400, y: 20 });
    const c = store.addNode(canvas.id, { type: "note", title: "C", content: "child" });
    const group = store.addNode(canvas.id, { type: "group", title: "G", children: [a.id, b.id] });
    const { edge } = store.addEdge(a.id, b.id, "calls");
    const order = store.getCanvas(canvas.id).nodes.map((n) => n.id);

    store.deleteNode(a.id);
    expect(store.getCanvas(canvas.id).nodes.map((n) => n.id)).toEqual([group.id, b.id, c.id]);
    expect(store.getCanvas(canvas.id).edges).toHaveLength(0);

    const { node: back } = store.restoreNode(a.id);
    const after = store.getCanvas(canvas.id);
    expect(back.id).toBe(a.id);
    expect(back.title).toBe("A");
    expect(back.content).toBe("details");
    expect(back.x).toBe(10);
    expect(back.parentId).toBe(group.id);
    expect(after.nodes.map((n) => n.id)).toEqual(order);
    expect(after.edges).toContainEqual(edge);

    // Restoring is a one-shot: the record is consumed.
    expect(() => store.restoreNode(a.id)).toThrow(/not in the undo history/);
    // Arrows whose other end is gone are not brought back.
    store.deleteNode(b.id);
    store.deleteNode(a.id);
    store.restoreNode(a.id);
    expect(store.getCanvas(canvas.id).edges).toHaveLength(0);
  });

  test("keeps workspaces apart: canvases belong to a session and never leak into another", () => {
    const def = store.createCanvas("Shared");
    const a = store.createCanvas("Board", "board", undefined, "ses_a");
    const b = store.createCanvas("Board", "board", undefined, "ses_b");
    expect(a.id).toBe("ses-a-board");
    expect(b.id).toBe("ses-b-board");
    expect(a.session).toBe("ses_a");
    const defaults = store.listCanvases().map((c) => c.id);
    expect(defaults).toContain(def.id);
    expect(defaults).not.toContain(a.id);
    expect(store.listCanvases("ses_a").map((c) => c.id)).toEqual([a.id]);
    expect(store.listCanvases("*").length).toBeGreaterThanOrEqual(3);
    const sessions = store.listSessions();
    expect(sessions[0].id).toBeNull();
    // Other test files share this store, so look only at the two workspaces made here.
    expect(sessions.filter((s) => s.id === "ses_a" || s.id === "ses_b")).toEqual([{ id: "ses_a", canvases: 1 }, { id: "ses_b", canvases: 1 }]);

    // The "main" canvas of a workspace is created on first use and then reused.
    const mainA = store.defaultCanvas("ses_a");
    expect(mainA.id).toBe("ses-a-main");
    expect(store.defaultCanvas("ses_a").id).toBe(mainA.id);
    expect(store.defaultCanvas().id).toBe("main");

    expect(store.listBoards("ses_a")).toEqual([]);
    store.addNode(a.id, { type: "note", content: "x" });
    expect(store.listBoards("ses_a")).toHaveLength(1);
    expect(store.listBoards().some((b) => b.canvasId === a.id)).toBe(false);
  });

  test("imports into a session when one is given, otherwise keeps each canvas's own", () => {
    const one = store.createCanvas("One", "board", undefined, "s1");
    const two = store.createCanvas("Two");
    const snapshot = [one.id, two.id].map((id) => JSON.parse(JSON.stringify(store.getCanvas(id))));
    const [a, b] = store.importCanvasSnapshots(snapshot, "", "s2");
    expect(store.getCanvas(a.id).session).toBe("s2");
    expect(store.getCanvas(b.id).session).toBe("s2");
    const [c, d] = store.importCanvasSnapshots(snapshot, "");
    expect(store.getCanvas(c.id).session).toBe("s1");
    expect(store.getCanvas(d.id).session).toBeUndefined();
  });

  test("lists every board on every canvas for the quick switcher", () => {
    const one = store.createCanvas("Boards One");
    const two = store.createCanvas("Boards Two");
    const note = store.addNode(one.id, { type: "note", title: "N", content: "" });
    const app = store.addNode(two.id, { type: "html", title: "H", content: "" });
    expect(store.listBoards()).toContainEqual({ canvasId: one.id, canvasName: "Boards One", id: note.id, title: "N", type: "note" });
    expect(store.listBoards()).toContainEqual({ canvasId: two.id, canvasName: "Boards Two", id: app.id, title: "H", type: "html" });
  });

  test("keeps annotations, sends them as a batch and resolves them", () => {
    const canvas = store.createCanvas("Annotation Test");
    const board = store.addNode(canvas.id, { type: "html", title: "Screen", content: "" });
    const pin = store.addAnnotation(canvas.id, { kind: "pin", text: "bigger", nodeId: board.id, x: 10, y: 20, ax: 110, ay: 220 });
    const stroke = store.addAnnotation(canvas.id, { kind: "stroke", x: 0, y: 0, ax: 0, ay: 0, points: [0, 0, 5, 5], color: "#7ab4e8" });
    expect(pin.status).toBe("open");
    expect(stroke.color).toBe("#7ab4e8");
    expect(() => store.addAnnotation(canvas.id, { kind: "blob" } as any)).toThrow(/kind must be one of/);
    expect(store.addAnnotation(canvas.id, { kind: "pin", nodeId: "nope", x: 1, y: 1 }).nodeId).toBeUndefined();

    expect(store.listAnnotations(canvas.id, "open")).toHaveLength(3);
    expect(store.listAnnotations(canvas.id, "active")).toHaveLength(3);
    const { batch, annotations } = store.sendAnnotations(canvas.id, [pin.id, stroke.id], "please");
    expect(annotations.map((a) => a.id).sort()).toEqual([pin.id, stroke.id].sort());
    expect(batch.message).toBe("please");
    expect(store.listAnnotations(canvas.id, "open")).toHaveLength(1);
    expect(store.listAnnotations(canvas.id, "sent")).toHaveLength(2);
    store.sendAnnotations(canvas.id); // the remaining open mark, with no ids given
    expect(store.listAnnotations(canvas.id, "open")).toHaveLength(0);
    expect(() => store.sendAnnotations(canvas.id)).toThrow(/nothing to send/);

    const { annotation } = store.updateAnnotation(pin.id, { status: "resolved", reply: "done" });
    expect(annotation.reply).toBe("done");
    expect(store.listAnnotations(canvas.id, "active")).toHaveLength(2);
    expect(store.listAnnotations(undefined, "all").some((a) => a.id === stroke.id && a.canvasId === canvas.id)).toBe(true);

    store.deleteAnnotation(stroke.id);
    expect(store.getCanvas(canvas.id).annotations).toHaveLength(2);
    expect(() => store.deleteAnnotation(stroke.id)).toThrow(/not found/);
  });

  test("detaches annotations from a deleted board and re-anchors them on import", () => {    const canvas = store.createCanvas("Annotation Import");
    const board = store.addNode(canvas.id, { type: "html", title: "Screen", content: "", x: 100, y: 50 });
    const pin = store.addAnnotation(canvas.id, { kind: "pin", text: "here", nodeId: board.id, x: 10, y: 20, ax: 110, ay: 70 });

    const [imported] = store.importCanvasSnapshots([JSON.parse(JSON.stringify(store.getCanvas(canvas.id)))], "copy-");
    const copy = store.getCanvas(imported.id);
    expect(copy.annotations).toHaveLength(1);
    expect(copy.annotations[0].text).toBe("here");
    expect(copy.annotations[0].id).not.toBe(pin.id);
    expect(copy.annotations[0].nodeId).toBe(copy.nodes[0].id);

    store.deleteNode(board.id);
    const left = store.getCanvas(canvas.id).annotations![0];
    expect(left.nodeId).toBeUndefined();
    expect(left.ax).toBe(110);
    expect(left.ay).toBe(70);
  });

  test("builds a UML model: classes, relations, state machines and sequences", () => {
    const canvas = store.createCanvas("UML Test", "uml");
    expect(store.getCanvas(canvas.id).mode).toBe("uml");
    const order = store.umlDefineClass(canvas.id, {
      name: "Order", attributes: ["+ id: string", "items: OrderItem[]"],
      operations: ["place(item: Item, qty: number): Order", "abstract run()"],
    });
    const item = store.umlDefineClass(canvas.id, { name: "OrderItem", attributes: ["sku: string"] });
    const entity = store.umlDefineClass(canvas.id, { name: "Entity", kind: "interface", operations: ["id(): string"] });
    const status = store.umlDefineClass(canvas.id, { name: "OrderStatus", kind: "enum", values: ["Draft", "Placed"] });
    expect(order.cls.attributes[1]).toEqual({ name: "items", type: "OrderItem[]", visibility: "+", isStatic: false });
    expect(order.cls.operations[0].params).toEqual([{ name: "item", type: "Item" }, { name: "qty", type: "number" }]);
    expect(order.cls.operations[1].isAbstract).toBe(true);
    expect(item.cls.x).toBe(300); // auto-placed in the next grid cell
    expect(status.cls.values).toEqual(["Draft", "Placed"]);

    // Defining the same name again replaces the class and keeps its id.
    const again = store.umlDefineClass(canvas.id, { name: "Order", attributes: ["id: string"] });
    expect(again.created).toBe(false);
    expect(again.cls.id).toBe(order.cls.id);
    expect(again.cls.attributes).toHaveLength(1);

    const comp = store.umlRelate(canvas.id, { from: "Order", to: "OrderItem", kind: "composition", to_mult: "0..*" });
    const inh = store.umlRelate(canvas.id, { from: "Order", to: "Entity", kind: "inheritance" });
    expect(comp.relation.toMult).toBe("0..*");
    expect(inh.relation.from).toBe(order.cls.id);
    expect(() => store.umlRelate(canvas.id, { from: "Order", to: "Nope" })).toThrow(/unknown class/);
    // A class may relate to itself (a recursive structure).
    expect(store.umlRelate(canvas.id, { from: "Order", to: "Order", kind: "aggregation", to_mult: "0..*" }).relation.to).toBe(order.cls.id);

    store.umlAddState(canvas.id, { name: "Draft", class: "Order", initial: true, entry: "init()" });
    const placed = store.umlAddState(canvas.id, { name: "Placed", class: "Order" });
    const t = store.umlAddTransition(canvas.id, { from: "Draft", to: "Placed", event: "place", guard: "valid", action: "save()" });
    expect(t.transition.guard).toBe("valid");
    expect(t.transition.to).toBe(placed.state.id);
    expect(() => store.umlAddState(canvas.id, { name: "Draft", class: "Order" })).toThrow(/already exists/);

    const seq = store.umlAddSequence(canvas.id, { name: "Checkout", lifelines: ["Client", { name: "API", class: "Order" }] });
    expect(seq.sequence.lifelines.map((l) => l.name)).toEqual(["Client", "API"]);
    expect(seq.sequence.lifelines[1].classId).toBe(order.cls.id);
    store.umlAddMessage(canvas.id, "Checkout", { from: "Client", to: "API", name: "place(cart)" });
    store.umlAddMessage(canvas.id, "Checkout", { from: "API", to: "Client", name: "order", kind: "return" });
    expect(() => store.umlAddMessage(canvas.id, "Checkout", { from: "Client", to: "Ghost", name: "x" })).toThrow(/unknown lifeline/);
    expect(store.umlAddFragment(canvas.id, "Checkout", { kind: "alt", guard: "ok", from: 0, to: 1 }).fragment.to).toBe(1);
    expect(() => store.umlAddFragment(canvas.id, "Checkout", { kind: "loop", from: 0, to: 5 })).toThrow(/from\/to/);

    store.umlMove(canvas.id, [{ kind: "class", id: order.cls.id, x: 40, y: 60 }]);
    expect(store.getUml(canvas.id).classes[0]).toMatchObject({ x: 40, y: 60 });

    // Removing a class takes its relations and its state machine with it.
    store.umlRemoveClass(canvas.id, "Order");
    const m = store.getUml(canvas.id);
    expect(m.classes.map((c) => c.name)).toEqual(["OrderItem", "Entity", "OrderStatus"]);
    expect(m.relations).toHaveLength(0);
    expect(m.states).toHaveLength(0);
    expect(m.transitions).toHaveLength(0);
    expect(m.sequences[0].lifelines[1].classId).toBeUndefined();
  });

  test("reads optional and grouped members, and reports the lines it cannot read", () => {
    const c = store.createCanvas("UML Parse", "uml");
    const r = store.umlDefineClass(c.id, {
      name: "Node",
      attributes: ["note?: string", "- x, y: number", "map: Map<string, number>", "state.get: any", "1bad: string"],
      operations: ["resize(w: number, h?: number): void", "pairs(m: Map<string, number>): void", "state.get()", "f(a.b: x)"],
    });
    expect(r.cls.attributes).toEqual([
      { name: "note", type: "string", visibility: "+", isStatic: false, optional: true },
      { name: "x", type: "number", visibility: "-", isStatic: false },
      { name: "y", type: "number", visibility: "-", isStatic: false },
      { name: "map", type: "Map<string, number>", visibility: "+", isStatic: false },
    ]);
    expect(r.cls.operations[0].params).toEqual([{ name: "w", type: "number" }, { name: "h", type: "number", optional: true }]);
    expect(r.cls.operations[1].params).toEqual([{ name: "m", type: "Map<string, number>" }]);
    expect(r.rejected).toEqual(["state.get: any", "1bad: string", "state.get()", "f(a.b: x)"]);
  });

  test("removes any UML element with what depends on it", () => {
    const c = store.createCanvas("UML Remove", "uml");
    store.umlDefineClass(c.id, { name: "A" });
    store.umlDefineClass(c.id, { name: "B" });
    const rel = store.umlRelate(c.id, { from: "A", to: "B" }).relation;
    store.umlAddState(c.id, { name: "Idle", initial: true });
    store.umlAddState(c.id, { name: "Busy" });
    const t1 = store.umlAddTransition(c.id, { from: "Idle", to: "Busy", event: "go" }).transition;
    store.umlAddTransition(c.id, { from: "Busy", to: "Idle", event: "done" });
    store.umlAddSequence(c.id, { name: "S", lifelines: ["P", "Q"] });
    const msgs = ["m0", "m1", "m2", "m3"].map((name) => store.umlAddMessage(c.id, "S", { from: "P", to: "Q", name }).message);
    const loop = store.umlAddFragment(c.id, "S", { kind: "loop", from: 1, to: 3 }).fragment;
    const opt = store.umlAddFragment(c.id, "S", { kind: "opt", from: 2, to: 2 }).fragment;

    store.umlRemove(c.id, "relation", rel.id);
    store.umlRemove(c.id, "transition", t1.id);
    let m = store.getUml(c.id);
    expect(m.relations).toHaveLength(0);
    expect(m.transitions.map((t) => t.event)).toEqual(["done"]);

    // Removing m2 keeps the loop around m1..m3 (now m1..m3 at 1..2) and drops the opt that only held m2.
    store.umlRemove(c.id, "message", msgs[2].id);
    m = store.getUml(c.id);
    expect(m.sequences[0].messages.map((x) => x.name)).toEqual(["m0", "m1", "m3"]);
    expect(m.sequences[0].fragments).toEqual([{ ...loop, from: 1, to: 2 }]);
    expect(opt.id).toBeTruthy();

    store.umlRemove(c.id, "fragment", loop.id);
    expect(store.getUml(c.id).sequences[0].fragments).toHaveLength(0);
    expect(store.umlRemove(c.id, "state", "Busy").removed).toBe('state "Busy" and 1 transition(s)');
    store.umlRemove(c.id, "sequence", "S");
    store.umlRemove(c.id, "class", "A");
    m = store.getUml(c.id);
    expect([m.states.length, m.transitions.length, m.sequences.length, m.classes.length]).toEqual([1, 0, 0, 1]);
    expect(() => store.umlRemove(c.id, "transition", "t-nope")).toThrow(/not found/);
    expect(() => store.umlRemove(c.id, "lifeline", "P")).toThrow(/kind must be/);
  });

  test("keeps a class's stereotype when it is redefined without one", () => {
    const c = store.createCanvas("UML Stereo", "uml");
    store.umlDefineClass(c.id, { name: "Shape", stereotype: "abstract" });
    expect(store.umlDefineClass(c.id, { name: "Shape", attributes: ["area: number"] }).cls.stereotype).toBe("abstract");
    expect(store.umlDefineClass(c.id, { name: "Shape", stereotype: "" }).cls.stereotype).toBeUndefined();
  });

  test("never gives a canvas the reserved id \"default\"", () => {
    expect(store.createCanvas("Default").id).not.toBe("default");
  });

  test("an import that is refused leaves no canvases behind", () => {
    const before = store.listCanvases("*").length;
    const tooMany = Object.fromEntries(Array.from({ length: 300 }, (_, i) => [`k${i}`, i]));
    expect(() => store.importCanvasSnapshots([
      { id: "a", name: "A", nodes: [], edges: [] } as any,
      { id: "b", name: "B", nodes: [], edges: [], shared: tooMany } as any,
    ])).toThrow();
    expect(store.listCanvases("*").length).toBe(before);
  });

  test("an imported mark keeps only a plain colour", () => {
    const [imported] = store.importCanvasSnapshots([{
      id: "marks", name: "Marks", nodes: [], edges: [],
      annotations: [
        { kind: "rect", x: 0, y: 0, w: 10, h: 10, color: "red\"/><img src=x onerror=alert(1)>" },
        { kind: "rect", x: 0, y: 0, w: 10, h: 10, color: "#3a7" },
      ],
    } as any]);
    expect(store.getCanvas(imported.id).annotations!.map((a) => a.color)).toEqual(["#e05a5a", "#3a7"]);
  });

  test("carries a UML model through an import", () => {
    const c = store.createCanvas("UML Import", "uml");
    store.umlDefineClass(c.id, { name: "A" });
    store.umlDefineClass(c.id, { name: "B" });
    store.umlRelate(c.id, { from: "A", to: "B", kind: "association" });
    store.umlAddSequence(c.id, { name: "S", lifelines: ["A", "B"] });
    const [imported] = store.importCanvasSnapshots([JSON.parse(JSON.stringify(store.getCanvas(c.id)))], "copy-");
    const m = store.getUml(imported.id);
    expect(store.getCanvas(imported.id).mode).toBe("uml");
    expect(m.classes.map((x) => x.name)).toEqual(["A", "B"]);
    expect(m.relations[0].from).toBe(m.classes[0].id);
    expect(m.sequences[0].lifelines).toHaveLength(2);
  });

  test("imports snapshots as new canvases and remaps every reference", () => {
    const snapshot = (id: string, name: string, extra: Record<string, unknown> = {}) => ({
      id,
      name,
      mode: "diagram",
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
      nodes: [
        {
          id: `${id}-n1`, type: "card", title: "One", content: "details", x: 0, y: 0, w: 260, h: 118,
          author: "agent", rev: 1, createdAt: new Date().toISOString(), updatedAt: new Date().toISOString(), history: [],
        },
        {
          id: `${id}-n2`, type: "card", title: "Two", content: "", x: 300, y: 0, w: 260, h: 118,
          author: "agent", rev: 1, createdAt: new Date().toISOString(), updatedAt: new Date().toISOString(), history: [],
        },
      ],
      edges: [{ id: `${id}-e1`, from: `${id}-n1`, to: `${id}-n2`, label: "calls" }],
      links: extra.links ?? [],
      ...extra,
    });

    const one = snapshot("snap-one", "Snap One", { parentCanvasId: "snap-two", links: ["snap-two"] });
    const two = snapshot("snap-two", "Snap Two", { links: ["snap-one"] });
    const [importedOne, importedTwo] = store.importCanvasSnapshots(
      [one as any, two as any],
      "restored-",
    );

    expect(importedOne.originalId).toBe("snap-one");
    expect(importedOne.name).toBe("restored-Snap One");
    expect(importedOne.id).not.toBe("snap-one");

    const restored = store.getCanvas(importedOne.id);
    const restoredTwo = store.getCanvas(importedTwo.id);
    expect(restored.links).toEqual([restoredTwo.id]);
    expect(restoredTwo.links).toEqual([restored.id]);
    expect(restored.parentCanvasId).toBe(restoredTwo.id);

    // Edge endpoints point at the freshly allocated node ids, not the imported ones.
    const edge = restored.edges[0];
    const nodeIds = restored.nodes.map((n) => n.id);
    expect(nodeIds).toContain(edge.from);
    expect(nodeIds).toContain(edge.to);
    expect(edge.from).not.toBe("snap-one-n1");
    expect(edge.label).toBe("calls");
  });
});
