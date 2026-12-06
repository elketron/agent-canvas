// Board-mode checks: click-to-focus, hopping between boards, the quick switcher, the minimap,
// undo/redo, and what the agent sees of it (viewer.focusedNodeId).
import type { Browser } from "playwright-core";
import {
  api, callMcp, emptyPoint, focusState, makeChecker, mcpText, near, newPage, nodeIds, openCanvas, rectOf, sel, viewOf,
} from "./harness";
import type { FocusIds } from "./seed";

export async function focusSuite(browser: Browser, base: string, ids: FocusIds): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors } = await newPage(browser);
  const swState = () => page.evaluate(() => ({
    open: document.querySelector<HTMLDialogElement>("#switcher")!.open,
    rows: [...document.querySelectorAll("#swList .sw-row")].map((r) => ({
      name: r.querySelector(".sw-name")!.textContent ?? "",
      meta: r.querySelector(".sw-meta")!.textContent ?? "",
      active: r.classList.contains("active"),
      marked: !!r.querySelector("mark"),
    })),
    groups: [...document.querySelectorAll("#swList .sw-group")].map((g) => g.textContent ?? ""),
    count: document.querySelector("#swCount")!.textContent ?? "",
    input: document.activeElement?.id ?? "",
  }));
  const mm = () => page.evaluate(() => {
    const el = document.querySelector<HTMLElement>("#minimap")!;
    const svg = document.querySelector<SVGSVGElement>("#minimapSvg")!;
    const r = svg.getBoundingClientRect();
    return {
      hidden: el.hidden,
      collapsed: el.classList.contains("collapsed"),
      nodes: [...svg.querySelectorAll<HTMLElement>("[data-mm-node]")].map((n) => n.dataset.mmNode!),
      view: svg.querySelectorAll(".mm-view").length,
      rect: { x: r.x, y: r.y, w: r.width, h: r.height },
    };
  });
  const nodeApi = (id: string) => api<any>(base, "GET", `/api/nodes/${id}`);
  const canvasApi = () => api<any>(base, "GET", `/api/canvases/${ids.canvas}`);

  // ---------- click to focus ----------
  await openCanvas(page, base, ids.canvas);
  const overview = await viewOf(page);
  check("boards are placed", (await nodeIds(page)).length === 5);

  await page.click(`${sel(ids.a)} .head`);
  await page.waitForTimeout(600);
  let st = await focusState(page);
  check("click focuses the board", st.focused.length === 1 && st.focused[0] === ids.a, JSON.stringify(st.focused));
  check("all other boards dim", st.dimmed.length === 4 && !st.dimmed.includes(ids.a), `${st.dimmed.length} dimmed`);
  check("focus bar shows title + position", st.bar && st.title === "Login screen" && st.count === "1/5", `${st.title} ${st.count}`);
  check("url hash tracks the focused board", st.hash === `#node=${ids.a}`, st.hash);
  check("hint switches to the focused variant", /hop between boards/.test(st.hint), st.hint);
  let r = await rectOf(page, ids.a);
  const vis = { w: 1440 - 96 - 224, h: 900 - 70 - 96 }; // free area with the minimap open
  check("focused board fills the free area (limited by one axis)",
    (Math.abs(r.w - vis.w * 0.8) < 12 || Math.abs(r.h - vis.h * 0.8) < 12) && r.w <= vis.w * 0.8 + 12 && r.h <= vis.h * 0.8 + 12,
    `${Math.round(r.w)}x${Math.round(r.h)} in ${Math.round(vis.w * 0.8)}x${Math.round(vis.h * 0.8)}`);
  check("focused board is on screen", r.x > 0 && r.y > 50 && r.x + r.w < 1440 && r.y + r.h < 900, JSON.stringify(r));
  let map = await mm();
  check("focused board stays clear of the minimap", r.x + r.w <= map.rect.x, `board ends ${Math.round(r.x + r.w)}, minimap starts ${Math.round(map.rect.x)}`);

  // ---------- hop by clicking ----------
  await page.click(`${sel(ids.b)} .body`, { position: { x: 60, y: 200 } });
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("clicking a dimmed board's body hops focus (iframe click-through)", st.focused[0] === ids.b && st.dimmed.length === 4, JSON.stringify(st.focused));
  check("focus bar updates", st.title === "Dashboard" && st.count === "2/5", `${st.title} ${st.count}`);

  // ---------- keyboard ----------
  await page.keyboard.press("ArrowRight");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("ArrowRight hops to the board on the right", st.focused[0] === ids.e && st.count === "3/5", `${st.focused[0]} ${st.count}`);
  await page.keyboard.press("ArrowDown");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("ArrowDown hops to a board below", [ids.n, ids.d].includes(st.focused[0]!), st.focused[0]);
  await page.keyboard.press("ArrowUp");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("ArrowUp hops back to the row above", [ids.a, ids.b, ids.e].includes(st.focused[0]!), st.focused[0]);

  const startCount = st.count;
  await page.keyboard.press("Tab");
  await page.waitForTimeout(500);
  const afterTab = (await focusState(page)).count;
  await page.keyboard.press("Shift+Tab");
  await page.waitForTimeout(500);
  st = await focusState(page);
  check("Tab then Shift+Tab returns to the same board", st.count === startCount && afterTab !== startCount, `${startCount} -> ${afterTab} -> ${st.count}`);

  // ---------- focus bar ----------
  await page.click("#focusNext");
  await page.waitForTimeout(500);
  st = await focusState(page);
  check("focus bar › goes forward", st.bar && st.count === afterTab, st.count);
  await page.click("#focusPrev");
  await page.waitForTimeout(500);
  st = await focusState(page);
  check("focus bar ‹ goes back", st.bar && st.count === startCount, st.count);

  // ---------- leaving focus ----------
  await page.keyboard.press("Escape");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("Esc leaves focus", st.focused.length === 0 && st.dimmed.length === 0 && !st.bar && !st.hasFocus, JSON.stringify(st));
  check("Esc restores the overview camera", near(await viewOf(page), overview));
  check("hash cleared", st.hash === "", st.hash);

  await page.click(`${sel(ids.d)} .head`);
  await page.waitForTimeout(600);
  let empty = await emptyPoint(page);
  await page.mouse.click(empty.x, empty.y);
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("click on empty canvas leaves focus", st.focused.length === 0 && !st.bar && st.dimmed.length === 0, JSON.stringify(st));
  check("camera back at the overview", near(await viewOf(page), overview));

  const a0 = await rectOf(page, ids.a);
  const grab = { x: a0.x + 40, y: a0.y + 6 }; // inside the title text of the header
  await page.mouse.move(grab.x, grab.y);
  await page.mouse.down();
  await page.mouse.move(grab.x + 100, grab.y + 50, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  st = await focusState(page);
  const a1 = await rectOf(page, ids.a);
  check("drag does not focus", st.focused.length === 0, JSON.stringify(st.focused));
  check("drag still moves the board", Math.abs(a1.x - a0.x - 100) < 3 && Math.abs(a1.y - a0.y - 50) < 3, `${JSON.stringify(a0)} -> ${JSON.stringify(a1)}`);
  // Drag it back so the canvas is as it was.
  await page.mouse.move(a1.x + 40, a1.y + 6);
  await page.mouse.down();
  await page.mouse.move(a1.x + 40 - 100, a1.y + 6 - 50, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const a2 = await rectOf(page, ids.a);
  check("dragging back returns it", Math.abs(a2.x - a0.x) < 3 && Math.abs(a2.y - a0.y) < 3, JSON.stringify(a2));

  await page.click(`${sel(ids.a)} button[data-act="edit"]`);
  await page.waitForTimeout(400);
  st = await focusState(page);
  check("✎ does not focus the board", st.focused.length === 0 && await page.evaluate(() => document.querySelector<HTMLDialogElement>("#editor")!.open));
  await page.click("#edCancel");
  await page.waitForTimeout(200);

  await page.click(`${sel(ids.a)} .head`);
  await page.waitForTimeout(500);
  await page.click("#zoomIn");
  await page.waitForTimeout(400);
  st = await focusState(page);
  check("zoom keeps focus", st.focused[0] === ids.a, JSON.stringify(st.focused));
  await page.keyboard.press("f");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("F while focused returns to the overview", st.focused.length === 0 && st.dimmed.length === 0, JSON.stringify(st));

  await page.focus("#zoomIn");
  await page.keyboard.press("Tab");
  await page.waitForTimeout(200);
  st = await focusState(page);
  check("Tab inside the toolbar is not hijacked", st.focused.length === 0 && await page.evaluate(() => document.activeElement?.id === "fit"));

  // ---------- deep links, resize, pan, double-click ----------
  await openCanvas(page, base, ids.canvas, ids.e);
  st = await focusState(page);
  check("deep link #node= focuses on load", st.focused[0] === ids.e && st.bar, JSON.stringify(st.focused));
  await page.keyboard.press("Escape");
  await page.waitForTimeout(600);
  const escView = await viewOf(page);
  await page.keyboard.press("f");
  await page.waitForTimeout(600);
  check("Esc after a deep-link load returns to the overview", near(escView, await viewOf(page)), JSON.stringify(escView));

  await page.click(`${sel(ids.b)} .head`);
  await page.waitForTimeout(600);
  await page.evaluate((id) => { location.hash = `node=${id}`; }, ids.a);
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("hashchange focuses the board", st.focused[0] === ids.a, JSON.stringify(st.focused));

  await page.setViewportSize({ width: 1000, height: 700 });
  await page.waitForTimeout(400);
  r = await rectOf(page, ids.a);
  const vis2 = { w: (1000 - 96 - 224) * 0.8, h: (700 - 70 - 96) * 0.8 };
  check("resize re-fits the focused board",
    r.x > 0 && r.x + r.w < 1000 && r.y > 50 && r.y + r.h < 700 && (Math.abs(r.w - vis2.w) < 12 || Math.abs(r.h - vis2.h) < 12),
    `${Math.round(r.w)}x${Math.round(r.h)} in ${Math.round(vis2.w)}x${Math.round(vis2.h)}`);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(400);
  st = await focusState(page);
  check("focus survives the resize", st.focused[0] === ids.a, JSON.stringify(st.focused));

  empty = await emptyPoint(page);
  await page.mouse.move(empty.x, empty.y);
  await page.mouse.down();
  await page.mouse.move(empty.x - 100, empty.y, { steps: 5 });
  await page.mouse.up();
  await page.waitForTimeout(400);
  st = await focusState(page);
  check("dragging the background pans without leaving focus", st.focused[0] === ids.a, JSON.stringify(st.focused));

  const before = (await nodeIds(page)).length;
  empty = await emptyPoint(page);
  await page.mouse.dblclick(empty.x, empty.y);
  await page.waitForTimeout(900);
  st = await focusState(page);
  check("double-click on empty canvas leaves focus and adds a note", st.focused.length === 0 && (await nodeIds(page)).length === before + 1);
  // Remove the note again through the API so the canvas is as it was (its undo entry goes with the reload below).
  const extra = (await canvasApi()).nodes.filter((n: any) => n.author === "user").map((n: any) => n.id);
  for (const id of extra) await api(base, "DELETE", `/api/nodes/${id}`);

  // ---------- quick switcher ----------
  await openCanvas(page, base, ids.canvas);
  await page.keyboard.press("Control+k");
  await page.waitForSelector("#switcher[open]");
  await page.waitForSelector("#swList .sw-row");
  let sw = await swState();
  check("⌘K opens the switcher, input focused", sw.open && sw.input === "swInput", sw.input);
  check("switcher lists this canvas first, then other boards, then canvases",
    sw.rows.length === 8 && sw.rows[0].name === "Login screen" && sw.rows[5].name === "Checkout" && sw.rows[5].meta === "Focus Other" && sw.rows[6].name === "Focus Other",
    `${sw.rows.length} rows: ${sw.rows.map((x) => x.name).join(", ")}`);
  check("switcher groups", sw.groups.join("|") === "This canvas|Boards on other canvases|Canvases", sw.groups.join("|"));

  await page.keyboard.type("dash");
  sw = await swState();
  check("typing filters and highlights", sw.rows.length === 1 && sw.rows[0].name === "Dashboard" && sw.rows[0].active && sw.rows[0].marked && sw.count === "1 match", JSON.stringify(sw.rows));
  await page.keyboard.press("Enter");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("Enter jumps to the board", !(await swState()).open && st.focused[0] === ids.b && st.count === "2/5", JSON.stringify(st.focused));

  await page.keyboard.press("Control+k");
  await page.waitForSelector("#switcher[open]");
  await page.waitForSelector("#swList .sw-row");
  await page.keyboard.type("settings");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
  st = await focusState(page);
  check("Esc closes the switcher without jumping", !(await swState()).open && st.focused[0] === ids.b, JSON.stringify(st.focused));

  await page.keyboard.press("Control+k");
  await page.waitForSelector("#swList .sw-row");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  sw = await swState();
  check("arrow keys move the highlight", sw.rows[2].name === "Settings" && sw.rows[2].active, sw.rows.findIndex((x) => x.active).toString());
  await page.keyboard.press("Enter");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("Enter opens the highlighted board", st.focused[0] === ids.e && st.count === "3/5", `${st.focused[0]} ${st.count}`);

  await page.keyboard.press("Control+k");
  await page.waitForSelector("#swList .sw-row");
  await page.click("#swList .sw-row:has-text('Flow')");
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("clicking a row jumps to that board", st.focused[0] === ids.d && st.count === "5/5", `${st.focused[0]} ${st.count}`);

  await page.keyboard.press("Control+k");
  await page.waitForSelector("#swList .sw-row");
  await page.keyboard.type("checkout");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(1000);
  st = await focusState(page);
  check("a board on another canvas loads that canvas and focuses it", page.url().includes(`canvas=${ids.other}`) && st.focused[0] === ids.x, `${page.url()} ${JSON.stringify(st.focused)}`);

  await page.keyboard.press("Control+k");
  await page.waitForSelector("#swList .sw-row");
  await page.keyboard.type("focus test");
  sw = await swState();
  check("canvases are searchable by name", sw.rows.length === 1 && sw.rows[0].name === "Focus Test", JSON.stringify(sw.rows.map((x) => x.name)));
  await page.keyboard.press("Enter");
  await page.waitForTimeout(1000);
  check("Enter on a canvas opens it", page.url().includes(`canvas=${ids.canvas}`) && (await nodeIds(page)).includes(ids.a), page.url());

  await page.click(`${sel(ids.a)} button[data-act="edit"]`);
  await page.waitForTimeout(300);
  await page.keyboard.press("Control+k");
  await page.waitForTimeout(200);
  check("⌘K stays out of the way while a dialog is open", !(await swState()).open);
  await page.click("#edCancel");

  const boards = await api<any[]>(base, "GET", "/api/boards");
  check("/api/boards indexes every board", boards.length === 6 && boards.every((b) => b.id && b.title && b.canvasId && b.canvasName), `${boards.length} boards`);

  // ---------- minimap ----------
  await openCanvas(page, base, ids.canvas);
  map = await mm();
  check("minimap shows one marker per board plus the viewport", !map.hidden && !map.collapsed && map.nodes.length === 5 && map.view === 1, JSON.stringify(map.nodes));
  check("minimap markers are the boards", [ids.a, ids.b, ids.e, ids.n, ids.d].every((id) => map.nodes.includes(id)));
  const marker = await page.locator(`#minimapSvg [data-mm-node="${ids.e}"]`).boundingBox();
  await page.mouse.click(marker!.x + marker!.width / 2, marker!.y + marker!.height / 2);
  await page.waitForTimeout(600);
  st = await focusState(page);
  check("clicking a minimap marker focuses that board", st.focused[0] === ids.e && st.count === "3/5", JSON.stringify(st.focused));

  const v0 = await viewOf(page);
  await page.mouse.move(marker!.x + marker!.width / 2, marker!.y + marker!.height / 2);
  await page.mouse.down();
  await page.mouse.move(marker!.x + marker!.width / 2 - 40, marker!.y + marker!.height / 2 - 10, { steps: 5 });
  await page.mouse.up();
  await page.waitForTimeout(300);
  const v1 = await viewOf(page);
  st = await focusState(page);
  check("dragging on the minimap moves the view", Math.abs(v1.x - v0.x) > 20 && v1.k === v0.k, `${JSON.stringify(v0)} -> ${JSON.stringify(v1)}`);
  check("minimap drag keeps the focus", st.focused[0] === ids.e, JSON.stringify(st.focused));

  await page.click("#minimapToggle");
  await page.waitForTimeout(200);
  check("minimap collapses", (await mm()).collapsed && await page.evaluate(() => getComputedStyle(document.querySelector("#minimapSvg")!).display === "none"));
  await openCanvas(page, base, ids.canvas);
  check("collapsed state is remembered", (await mm()).collapsed);
  await page.click("#minimapToggle");
  await page.waitForTimeout(200);
  check("minimap expands again", !(await mm()).collapsed);

  // ---------- undo / redo ----------
  await openCanvas(page, base, ids.canvas);
  const pos0 = await nodeApi(ids.a);
  check("undo starts disabled", await page.evaluate(() => document.querySelector<HTMLButtonElement>("#undoBtn")!.disabled && document.querySelector<HTMLButtonElement>("#redoBtn")!.disabled));
  const h0 = await rectOf(page, ids.a);
  await page.mouse.move(h0.x + 40, h0.y + 6);
  await page.mouse.down();
  await page.mouse.move(h0.x + 140, h0.y + 56, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const pos1 = await nodeApi(ids.a);
  check("move is persisted", Math.round(pos1.x - pos0.x) !== 0 && Math.round(pos1.y - pos0.y) !== 0, `${pos0.x},${pos0.y} -> ${pos1.x},${pos1.y}`);
  check("undo button enables after an edit", await page.evaluate(() => !document.querySelector<HTMLButtonElement>("#undoBtn")!.disabled));
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);
  const pos2 = await nodeApi(ids.a);
  check("⌘Z undoes the move", pos2.x === pos0.x && pos2.y === pos0.y, `${pos2.x},${pos2.y}`);
  check("redo button enables after undo", await page.evaluate(() => !document.querySelector<HTMLButtonElement>("#redoBtn")!.disabled));
  await page.keyboard.press("Control+Shift+z");
  await page.waitForTimeout(500);
  const pos3 = await nodeApi(ids.a);
  check("⇧⌘Z redoes the move", pos3.x === pos1.x && pos3.y === pos1.y, `${pos3.x},${pos3.y}`);
  await page.click("#undoBtn");
  await page.waitForTimeout(500);
  check("undo button undoes too", (await nodeApi(ids.a)).x === pos0.x);

  const corner = await rectOf(page, ids.a);
  await page.mouse.move(corner.x + corner.w - 5, corner.y + corner.h - 5);
  await page.mouse.down();
  await page.mouse.move(corner.x + corner.w + 60, corner.y + corner.h + 40, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const size1 = await nodeApi(ids.a);
  check("resize is persisted", size1.w > pos0.w && size1.h > pos0.h, `${pos0.w}x${pos0.h} -> ${size1.w}x${size1.h}`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);
  const size2 = await nodeApi(ids.a);
  check("⌘Z undoes the resize", size2.w === pos0.w && size2.h === pos0.h, `${size2.w}x${size2.h}`);

  const edgesBefore = (await canvasApi()).edges.length;
  await page.click(`${sel(ids.a)} button[data-act="del"]`);
  await page.waitForTimeout(600);
  let c = await canvasApi();
  check("✕ deletes the board and its arrows", c.nodes.length === 4 && c.edges.length === edgesBefore - 1, `${c.nodes.length} boards, ${c.edges.length} arrows`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(700);
  c = await canvasApi();
  const backNode = c.nodes.find((n: any) => n.id === ids.a);
  check("⌘Z brings the board back with the same id and content", backNode?.title === "Login screen" && backNode.content === pos0.content && backNode.x === pos0.x, backNode?.id);
  check("⌘Z restores its arrows", c.edges.length === edgesBefore && c.edges.some((e: any) => e.label === "sign in"), `${c.edges.length} arrows`);
  check("restored board is on screen again", (await nodeIds(page)).includes(ids.a));
  await page.keyboard.press("Control+Shift+z");
  await page.waitForTimeout(600);
  check("⇧⌘Z deletes it again", (await canvasApi()).nodes.length === 4);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(600);

  await openCanvas(page, base, ids.canvas);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(300);
  check("nothing to undo after a reload", await page.evaluate(() => [...document.querySelectorAll(".toast")].some((t) => /Nothing to undo/.test(t.textContent ?? ""))));

  // ---------- what the agent sees ----------
  await page.click(`${sel(ids.b)} .head`);
  await page.waitForTimeout(600);
  c = await canvasApi();
  check("server knows the focused board", c.viewer?.focusedNodeId === ids.b && Boolean(c.viewer?.at), JSON.stringify(c.viewer));
  const seen = JSON.parse(mcpText(await callMcp(base, "get_canvas", { canvas: ids.canvas })));
  check("agent's get_canvas reports viewer.focusedNodeId", seen.viewer?.focusedNodeId === ids.b && seen.nodes.length === 5, JSON.stringify(seen.viewer));
  await page.keyboard.press("Escape");
  await page.waitForTimeout(600);
  c = await canvasApi();
  check("leaving focus clears it", c.viewer?.focusedNodeId === null, JSON.stringify(c.viewer));

  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
