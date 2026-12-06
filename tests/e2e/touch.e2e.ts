// Touchscreen checks on a phone-sized page: one-finger pan (also when the finger starts on a board),
// moving a board by its header, pinch-zoom, and an app that only takes touches once it is focused.
import type { Browser, CDPSession, Page } from "playwright-core";
import { api, makeChecker } from "./harness";

type Pt = [number, number];

export async function touchSuite(browser: Browser, base: string): Promise<number> {
  const { check, failures } = makeChecker();
  const c = await api(base, "POST", "/api/canvases", { name: "Touch test", mode: "board" });
  const note = await api(base, "POST", `/api/canvases/${c.id}/nodes`, {
    type: "note", title: "Long note", content: "line\n".repeat(60), x: 0, y: 0, w: 300, h: 220,
  });
  const app = await api(base, "POST", `/api/canvases/${c.id}/nodes`, {
    type: "html", title: "App", content: "<button id=b onclick=\"canvas.emit('tapped')\">tap</button>", x: 360, y: 0, w: 400, h: 300,
  });

  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  const page: Page = await ctx.newPage();
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${base}/?canvas=${c.id}`);
  await page.waitForSelector("#world > .node");
  await page.waitForTimeout(800);
  // Phone layout: one compact toolbar row (the rest behind ⋯), and the minimap folded by default.
  const layout = () => page.evaluate(() => ({
    toolbar: Math.round(document.querySelector("#toolbar")!.getBoundingClientRect().height),
    addVisible: getComputedStyle(document.querySelector("#addGroup")!).display !== "none",
    minimapFolded: document.querySelector("#minimap")!.classList.contains("collapsed"),
    overflow: [...document.querySelectorAll<HTMLElement>("#toolbar > .group")]
      .filter((g) => g.offsetParent && g.getBoundingClientRect().right > innerWidth + 0.5).map((g) => g.id || g.className),
  }));
  let l = await layout();
  check("the toolbar is one compact row", l.toolbar < 50 && !l.addVisible, JSON.stringify(l));
  check("the minimap starts folded on a phone", l.minimapFolded);
  await page.tap("#toolbarMore");
  await page.waitForTimeout(200);
  l = await layout();
  check("⋯ unfolds every tool, all on screen", l.addVisible && l.overflow.length === 0, JSON.stringify(l));
  await page.tap("#viewport", { position: { x: 30, y: 780 } });
  await page.waitForTimeout(200);
  check("a tap on the canvas folds the tools again", !(await layout()).addVisible);
  await page.tap("#minimapToggle");
  check("opening the minimap on a phone is remembered for phones only", await page.evaluate(() =>
    localStorage.getItem("minimap:collapsed:small") === "0" && localStorage.getItem("minimap:collapsed") === null));
  await page.tap("#minimapToggle");

  // Hide the minimap: on a phone it covers the lower right, and these checks are about the canvas.
  await page.evaluate(() => { const m = document.querySelector<HTMLElement>("#minimap"); if (m) m.style.display = "none"; });
  const cdp: CDPSession = await ctx.newCDPSession(page);

  const touch = (type: string, pts: Pt[]) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
  async function drag(from: Pt, by: Pt) {
    await touch("touchStart", [from]);
    for (let i = 1; i <= 8; i++) await touch("touchMove", [[from[0] + (by[0] * i) / 8, from[1] + (by[1] * i) / 8]]);
    await touch("touchEnd", []);
    await page.waitForTimeout(150);
  }
  async function tap(at: Pt) {
    await touch("touchStart", [at]);
    await touch("touchEnd", []);
    await page.waitForTimeout(700);
  }
  const view = () => page.evaluate(() => {
    const m = /translate\(([-\d.]+)px, ([-\d.]+)px\) scale\(([-\d.]+)\)/.exec(document.querySelector<HTMLElement>("#world")!.style.transform)!;
    return { x: +m[1], y: +m[2], k: +m[3] };
  });
  const nodePos = (id: string) => page.evaluate((id) => {
    const el = document.querySelector<HTMLElement>(`#world > .node[data-id="${id}"]`)!;
    return { x: parseFloat(el.style.left), y: parseFloat(el.style.top) };
  }, id);
  /** A visible point inside an element, `inset` px from its top-left corner (clamped to the screen). */
  const pointIn = (q: string, inset = 20) => page.evaluate(([q, inset]) => {
    const r = document.querySelector(q as string)!.getBoundingClientRect();
    return [Math.min(innerWidth - 5, Math.max(5, r.x + (inset as number))), Math.min(innerHeight - 5, Math.max(5, r.y + (inset as number)))] as Pt;
  }, [q, inset] as const);
  const moved = (a: { x: number; y: number }, b: { x: number; y: number }, dx: number, dy: number) =>
    Math.abs(b.x - a.x - dx) < 1.5 && Math.abs(b.y - a.y - dy) < 1.5;

  // Fit the two boards side by side so every target is on screen.
  let v = await view();
  check("starts zoomed out to fit", v.k < 1, JSON.stringify(v));

  // One finger on empty canvas pans.
  const empty: Pt = [30, 780];
  v = await view();
  await drag(empty, [40, -60]);
  check("one finger pans the canvas", moved(v, await view(), 40, -60), JSON.stringify(await view()));

  // One finger that starts on a board's (scrollable) content pans too, and does not select it.
  v = await view();
  await drag(await pointIn(`[data-id="${note.id}"] .body`, 30), [30, 40]);
  check("a drag starting on a note's content pans", moved(v, await view(), 30, 40), JSON.stringify(await view()));
  check("…without selecting the note", !(await page.evaluate((id) => document.querySelector(`[data-id="${id}"]`)!.classList.contains("selected"), note.id)));

  // …and on an app that isn't focused (its iframe must not swallow the finger).
  v = await view();
  check("an unfocused app does not take touches",
    (await page.evaluate((id) => getComputedStyle(document.querySelector(`[data-id="${id}"] iframe`)!).pointerEvents, app.id)) === "none");
  await drag(await pointIn(`[data-id="${app.id}"] .body`, 30), [-25, 35]);
  check("a drag starting on an app pans", moved(v, await view(), -25, 35), JSON.stringify(await view()));

  // The header still moves the board.
  v = await view();
  const before = await nodePos(note.id);
  // Aim at the middle of the header: zoomed out it is only a few pixels tall, and the browser's touch
  // adjustment snaps a finger near its edge to the board's content instead.
  const headAt = await page.evaluate((id) => {
    const r = document.querySelector(`[data-id="${id}"] .head`)!.getBoundingClientRect();
    return [r.x + 30, r.y + r.height / 2] as Pt;
  }, note.id);
  await drag(headAt, [-50, 30]); // away from the app, so the two never overlap
  const after = await nodePos(note.id);
  check("dragging a header moves the board, not the canvas",
    moved(v, await view(), 0, 0) && Math.abs(after.x - before.x + 50 / v.k) < 3 && Math.abs(after.y - before.y - 30 / v.k) < 3,
    `${JSON.stringify(before)} → ${JSON.stringify(after)}`);

  // Pinch out: zoom doubles around the fingers' midpoint.
  const selectedIds = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>("#world > .node.selected")].map((n) => n.dataset.id).join());
  const selectedBefore = await selectedIds();
  v = await view();
  const mid: Pt = [195, 600];
  const worldMid = { x: (mid[0] - v.x) / v.k, y: (mid[1] - v.y) / v.k };
  await touch("touchStart", [[mid[0] - 50, mid[1]], [mid[0] + 50, mid[1]]]);
  for (let i = 1; i <= 10; i++) await touch("touchMove", [[mid[0] - 50 - i * 5, mid[1]], [mid[0] + 50 + i * 5, mid[1]]]);
  await touch("touchEnd", []);
  await page.waitForTimeout(150);
  let z = await view();
  check("pinching out zooms in 2×", Math.abs(z.k / v.k - 2) < 0.05, `${v.k.toFixed(3)} → ${z.k.toFixed(3)}`);
  check("…around the fingers' midpoint", Math.abs(worldMid.x * z.k + z.x - mid[0]) < 1.5 && Math.abs(worldMid.y * z.k + z.y - mid[1]) < 1.5);

  // Pinch in with a drifting midpoint: zooms back out and pans along.
  v = z;
  await touch("touchStart", [[95, 500], [295, 500]]);
  for (let i = 1; i <= 10; i++) await touch("touchMove", [[95 + i * 5, 500 + i * 3], [295 - i * 5, 500 + i * 3]]);
  // One finger lifts first; the other one moving afterwards must not pan.
  await touch("touchEnd", [[245, 530]]);
  const mid2 = await view();
  await touch("touchMove", [[200, 600]]);
  await touch("touchEnd", []);
  await page.waitForTimeout(150);
  z = await view();
  check("pinching in zooms out", Math.abs(z.k / v.k - 0.5) < 0.05, `${v.k.toFixed(3)} → ${z.k.toFixed(3)}`);
  check("the finger left after a pinch does nothing", moved(mid2, z, 0, 0), `${JSON.stringify(mid2)} → ${JSON.stringify(z)}`);
  check("the pinch did not change the selection", (await selectedIds()) === selectedBefore);

  // A tap on the app focuses it, and then it takes touches.
  await tap(await pointIn(`[data-id="${app.id}"] .body`, 30));
  check("tapping an app focuses it", (await page.evaluate(() => location.hash)) === `#node=${app.id}`);
  check("a focused app takes touches",
    (await page.evaluate((id) => getComputedStyle(document.querySelector(`[data-id="${id}"] iframe`)!).pointerEvents, app.id)) === "auto");
  await tap(await pointIn(`[data-id="${app.id}"] iframe`, 15));
  const events = await api(base, "GET", `/api/nodes/${app.id}/events`);
  check("…so a tap on its button reaches the app", events.some((e: any) => e.type === "tapped"), JSON.stringify(events));

  check("no page errors", errors.length === 0, errors.join(" | "));
  await ctx.close();
  return failures();
}
