import { describe, expect, test } from "bun:test";
import * as store from "../src/store";
import * as bundle from "../src/bundle";

const enc = new TextEncoder();
const dec = new TextDecoder();

describe("shared state", () => {
  test("sets, merges and removes keys, bumping the revision only on change", () => {
    const c = store.createCanvas("Shared Basics", "ui");
    expect(store.getShared(c.id)).toEqual({ rev: 0, values: {} });

    const a = store.setShared(c.id, { "filters.region": "eu", "selection.ids": [1, 2] }).change;
    expect(a.rev).toBe(1);
    expect(a.values).toEqual({ "filters.region": "eu", "selection.ids": [1, 2] });

    const same = store.setShared(c.id, { "filters.region": "eu" }).change;
    expect(same.rev).toBe(1);
    expect(same.values).toEqual({});

    const b = store.setShared(c.id, { "filters.region": null, "filters.year": 2026 }).change;
    expect(b.rev).toBe(2);
    expect(b.deleted).toEqual(["filters.region"]);
    expect(store.getShared(c.id).values).toEqual({ "selection.ids": [1, 2], "filters.year": 2026 });

    const r = store.setShared(c.id, { only: true }, { replace: true }).change;
    expect(r.deleted.sort()).toEqual(["filters.year", "selection.ids"]);
    expect(store.getShared(c.id)).toEqual({ rev: 3, values: { only: true } });
  });

  test("rejects bad keys and oversized stores without changing anything", () => {
    const c = store.createCanvas("Shared Limits", "ui");
    store.setShared(c.id, { keep: 1 });
    expect(() => store.setShared(c.id, { "": 1 })).toThrow();
    expect(() => store.setShared(c.id, { __proto__: 1 } as any)).not.toThrow(); // a literal __proto__ sets the prototype, not a key
    expect(() => store.setShared(c.id, JSON.parse('{"__proto__": 1}'))).toThrow();
    expect(() => store.setShared(c.id, [1, 2])).toThrow();
    const big = "x".repeat(100 * 1024);
    expect(() => store.setShared(c.id, { a: big, b: big, c: big, d: big, e: big, f: big })).toThrow(/limit/);
    expect(store.getShared(c.id)).toEqual({ rev: 1, values: { keep: 1 } });
  });
});

describe(".acanvas bundles", () => {
  function fixture() {
    const root = store.createCanvas("Bundle Root", "ui");
    const sub = store.createCanvas("Bundle Sub", "diagram", root.id);
    const linked = store.createCanvas("Bundle Linked", "board");
    const unrelated = store.createCanvas("Bundle Unrelated", "board");
    const card = store.addNode(root.id, { type: "card", title: "Drill", subCanvasId: sub.id });
    const app = store.addNode(root.id, { type: "html", title: "App", content: "<p>hi</p>", state: { open: true } });
    store.addNode(sub.id, { type: "note", title: "Deep", content: "down here" });
    store.addEdge(card.id, app.id, "drives");
    store.linkCanvases(root.id, linked.id);
    store.setShared(root.id, { "filters.region": "eu" });
    const pin = store.addAnnotation(root.id, { kind: "pin", text: "still open", nodeId: app.id, x: 10, y: 10 });
    const done = store.addAnnotation(root.id, { kind: "pin", text: "done already", x: 0, y: 0 });
    store.updateAnnotation(done.id, { status: "resolved" });
    return { root, sub, linked, unrelated, card, app, pin };
  }

  test("collects drill-down, child and (optionally) linked canvases, but not parents or strangers", () => {
    const f = fixture();
    const withLinks = store.connectedCanvases([f.root.id], { links: true }).map((c) => c.id);
    expect(withLinks.sort()).toEqual([f.root.id, f.sub.id, f.linked.id].sort());
    const noLinks = store.connectedCanvases([f.root.id]).map((c) => c.id);
    expect(noLinks.sort()).toEqual([f.root.id, f.sub.id].sort());
    expect(store.connectedCanvases([f.sub.id]).map((c) => c.id)).toEqual([f.sub.id]);
  });

  test("round-trips canvases, references, app state and shared state with fresh ids", () => {
    const f = fixture();
    const { bytes, manifest } = bundle.exportBundle([f.root.id]);
    expect(manifest.root).toBe(f.root.id);
    expect(manifest.canvases).toHaveLength(3);

    const files = bundle.unzip(bytes);
    expect([...files.keys()]).toContain("manifest.json");
    const rootEntry = manifest.canvases.find((c) => c.id === f.root.id)!;
    expect(JSON.parse(dec.decode(files.get(rootEntry.sharedFile!)!))).toEqual({ "filters.region": "eu" });
    const rootFile = JSON.parse(dec.decode(files.get(rootEntry.file)!));
    expect(rootFile.shared).toBeUndefined();
    expect(rootFile.annotations.map((a: any) => a.text)).toEqual(["still open"]); // resolved marks stay home

    const { imported, root } = bundle.importBundle(bytes, { namePrefix: "copy-", session: "bundle-test" });
    expect(imported).toHaveLength(3);
    expect(imported.every((c) => c.id !== c.originalId)).toBe(true);
    const newRoot = store.getCanvas(root);
    expect(newRoot.name).toBe("copy-Bundle Root");
    expect(newRoot.session).toBe("bundle-test");
    expect(store.getShared(root).values).toEqual({ "filters.region": "eu" });

    const newSub = imported.find((c) => c.originalId === f.sub.id)!.id;
    const newLinked = imported.find((c) => c.originalId === f.linked.id)!.id;
    const card = newRoot.nodes.find((n) => n.title === "Drill")!;
    const app = newRoot.nodes.find((n) => n.title === "App")!;
    expect(card.subCanvasId).toBe(newSub);
    expect(store.getCanvas(newSub).parentCanvasId).toBe(root);
    expect(newRoot.links).toEqual([newLinked]);
    expect(app.state).toEqual({ open: true });
    expect(newRoot.edges).toEqual([expect.objectContaining({ from: card.id, to: app.id, label: "drives" })]);
    expect(newRoot.annotations?.[0].nodeId).toBe(app.id);
  });

  test("zip output is readable by the system unzip", async () => {
    const f = fixture();
    const { bytes } = bundle.exportBundle([f.root.id]);
    const path = `${process.env.CANVAS_DATA_DIR}/../check.acanvas`;
    await Bun.write(path, bytes);
    const proc = Bun.spawnSync(["unzip", "-t", path]);
    if (proc.exitCode === null || proc.stderr.toString().includes("not found")) return; // no unzip here
    expect(proc.stdout.toString()).toContain("No errors detected");
  });

  test("refuses damaged, hostile and future bundles", () => {
    const manifest = (extra: object = {}) => enc.encode(JSON.stringify({
      format: bundle.BUNDLE_FORMAT, version: 1, root: "a",
      canvases: [{ id: "a", name: "A", mode: "board", file: "canvases/a.json" }], assets: [], ...extra,
    }));
    const canvas = enc.encode(JSON.stringify({ id: "a", name: "A", nodes: [], edges: [] }));

    expect(() => bundle.importBundle(enc.encode("not a zip at all, definitely"))).toThrow(/no zip directory/);
    expect(() => bundle.importBundle(bundle.zip([{ name: "../evil.json", data: canvas }]))).toThrow(/unsafe/);
    expect(() => bundle.importBundle(bundle.zip([{ name: "/abs.json", data: canvas }]))).toThrow(/unsafe/);
    expect(() => bundle.importBundle(bundle.zip([{ name: "canvases/a.json", data: canvas }]))).toThrow(/manifest.json/);
    expect(() => bundle.importBundle(bundle.zip([{ name: "manifest.json", data: manifest() }]))).toThrow(/canvases\/a.json/);
    expect(() => bundle.importBundle(bundle.zip([
      { name: "manifest.json", data: manifest({ version: 99 }) },
      { name: "canvases/a.json", data: canvas },
    ]))).toThrow(/newer/);

    // A checksum that does not match the data.
    const zipped = bundle.zip([{ name: "manifest.json", data: manifest() }, { name: "canvases/a.json", data: canvas }]);
    const damaged = zipped.slice();
    damaged[30 + "manifest.json".length + 8] ^= 0xff; // inside the first entry's compressed data
    expect(() => bundle.importBundle(damaged)).toThrow();

    // An entry claiming a small size that inflates to much more (a zip bomb) is cut off.
    const bomb = new Uint8Array(4 * 1024 * 1024);
    const ok = bundle.zip([{ name: "manifest.json", data: manifest() }, { name: "canvases/a.json", data: bomb }]);
    const view = new DataView(ok.buffer);
    let cd = -1;
    for (let i = ok.length - 22; i >= 0; i--) if (view.getUint32(i, true) === 0x06054b50) { cd = view.getUint32(i + 16, true); break; }
    let p = cd;
    p += 46 + view.getUint16(p + 28, true) + view.getUint16(p + 30, true) + view.getUint16(p + 32, true); // skip manifest entry
    view.setUint32(p + 24, 100, true); // lie: "100 bytes uncompressed"
    expect(() => bundle.unzip(ok)).toThrow();

    const good = bundle.importBundle(bundle.zip([{ name: "manifest.json", data: manifest() }, { name: "canvases/a.json", data: canvas }]));
    expect(good.imported).toHaveLength(1);
  });
});
