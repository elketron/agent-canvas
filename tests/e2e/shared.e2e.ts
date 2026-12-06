// Shared state between UI boards (canvas.shared) and .acanvas bundles, in a real browser.
import type { Browser, Frame, Page } from "playwright-core";
import { api, makeChecker, newPage, openCanvas } from "./harness";

// A board that shows every shared key in its body and keeps a log of what its listeners saw.
const BOARD = `<!doctype html><html><head><meta charset="utf-8"></head><body>
<pre id="out"></pre>
<script>
  window.seen = [];
  const draw = () => { document.getElementById("out").textContent = JSON.stringify(canvas.shared.all()); };
  draw();
  canvas.shared.on("*", (value, info) => { window.seen.push([info.key, value, info.origin]); draw(); });
</script></body></html>`;

async function appFrame(page: Page, nodeId: string): Promise<Frame> {
  for (let i = 0; i < 100; i++) {
    const f = page.frames().find((fr) => fr.url().includes(`/api/nodes/${nodeId}/app`));
    if (f && (await f.evaluate(() => Boolean((window as any).canvas)).catch(() => false))) return f;
    await page.waitForTimeout(50);
  }
  throw new Error(`app frame for ${nodeId} did not start`);
}

const sharedOf = (f: Frame) => f.evaluate(() => (window as any).canvas.shared.all());

async function until(fn: () => Promise<boolean>, ms = 3000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await fn().catch(() => false)) return true;
    await new Promise((r) => setTimeout(r, 40));
  }
  return false;
}

export async function sharedSuite(browser: Browser, base: string): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors } = await newPage(browser);

  const c = await api(base, "POST", "/api/canvases", { name: "Shared UI", mode: "ui" });
  const sub = await api(base, "POST", "/api/canvases", { name: "Shared UI detail", mode: "board", parentCanvasId: c.id });
  await api(base, "PATCH", `/api/canvases/${c.id}/shared`, { values: { "filters.region": "eu" } });
  const a = await api(base, "POST", `/api/canvases/${c.id}/nodes`, { type: "html", title: "Filters", content: BOARD });
  const b = await api(base, "POST", `/api/canvases/${c.id}/nodes`, { type: "html", title: "Chart", content: BOARD });
  await api(base, "POST", `/api/canvases/${c.id}/nodes`, { type: "card", title: "Detail", subCanvasId: sub.id });

  await openCanvas(page, base, c.id);
  const fa = await appFrame(page, a.id);
  const fb = await appFrame(page, b.id);

  check("boards start with the canvas's shared state", JSON.stringify(await sharedOf(fb)) === '{"filters.region":"eu"}');

  // One board writes, the other sees it.
  await fa.evaluate(() => (window as any).canvas.shared.set("filters.region", "us"));
  check("a write on one board reaches the other", await until(async () => (await sharedOf(fb))["filters.region"] === "us"));
  const seenB = await fb.evaluate(() => (window as any).seen);
  check("the other board's listener fires as remote", JSON.stringify(seenB.at(-1)) === '["filters.region","us","remote"]', JSON.stringify(seenB));

  // The agent writes (what set_shared_state does).
  await api(base, "PATCH", `/api/canvases/${c.id}/shared`, { values: { "selection.ids": [3, 5] } });
  check("an agent write reaches every board", await until(async () =>
    JSON.stringify((await sharedOf(fa))["selection.ids"]) === "[3,5]" && JSON.stringify((await sharedOf(fb))["selection.ids"]) === "[3,5]"));

  // A burst of writes without waiting: every board ends on the last value, and never rolls back after it.
  await fa.evaluate(() => { for (let i = 1; i <= 25; i++) (window as any).canvas.shared.set("counter", i); });
  check("a burst of writes settles on the last value everywhere", await until(async () =>
    (await sharedOf(fa)).counter === 25 && (await sharedOf(fb)).counter === 25));
  await page.waitForTimeout(400);
  check("…and stays there", (await sharedOf(fa)).counter === 25 && (await sharedOf(fb)).counter === 25);
  const server = await api(base, "GET", `/api/canvases/${c.id}/shared`);
  check("…and the server holds it", server.values.counter === 25, JSON.stringify(server.values));

  // Two boards writing different keys at once: neither loses the other's.
  await Promise.all([
    fa.evaluate(() => (window as any).canvas.shared.set("from.a", true)),
    fb.evaluate(() => (window as any).canvas.shared.set("from.b", true)),
  ]);
  check("simultaneous writes of different keys both land", await until(async () => {
    const [x, y] = [await sharedOf(fa), await sharedOf(fb)];
    return x["from.a"] && x["from.b"] && y["from.a"] && y["from.b"];
  }));

  // Removal, and a refused write rolls back.
  await fb.evaluate(() => (window as any).canvas.shared.delete("from.b"));
  check("delete removes the key on every board", await until(async () => !("from.b" in (await sharedOf(fa)))));
  const refused = await fa.evaluate(async () => {
    try { await (window as any).canvas.shared.set("huge", "x".repeat(200 * 1024)); return "accepted"; } catch (e: any) { return e.message; }
  });
  check("an oversized write is refused", /limit/.test(refused), refused);
  check("…and rolled back on the board", !("huge" in (await sharedOf(fa))));

  // Bundle: download what the ⤓ button links to, open it again with the ⤒ input.
  const res = await fetch(`${base}/api/canvases/${c.id}/bundle`);
  const bytes = new Uint8Array(await res.arrayBuffer());
  check("the bundle downloads as an .acanvas attachment",
    res.ok && /filename=".*\.acanvas"/.test(res.headers.get("content-disposition") ?? "") && bytes[0] === 0x50 && bytes[1] === 0x4b);
  const before = (await api(base, "GET", "/api/canvases")).length;
  await page.setInputFiles("#importFile", { name: "shared-ui.acanvas", mimeType: "application/zip", buffer: Buffer.from(bytes) });
  check("opening it switches to the imported root", await until(async () => {
    const id = new URL(page.url()).searchParams.get("canvas");
    return Boolean(id && id !== c.id && id.startsWith("shared-ui"));
  }, 5000), page.url());
  const after = await api(base, "GET", "/api/canvases");
  check("the root and its drill-down canvas are imported", after.length === before + 2, `${before} → ${after.length}`);
  const newRoot = new URL(page.url()).searchParams.get("canvas")!;
  const copy = await api(base, "GET", `/api/canvases/${newRoot}`);
  const copyApp = copy.nodes.find((n: any) => n.title === "Chart");
  const fc = await appFrame(page, copyApp.id);
  const shared = await sharedOf(fc);
  check("the imported boards share the exported state", shared.counter === 25 && shared["filters.region"] === "us", JSON.stringify(shared));
  const drill = copy.nodes.find((n: any) => n.title === "Detail");
  check("the drill-down points at the imported copy", drill.subCanvasId !== sub.id && after.some((x: any) => x.id === drill.subCanvasId));

  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
