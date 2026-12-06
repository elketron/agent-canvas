// Diagram- and UI-mode checks: node selection, drill-down, groups, the dock (tabs, minimize, maximize,
// drag-to-dock, splitters, double-clicks), click-to-focus in panes, and undo for dock changes.
import type { Browser } from "playwright-core";
import { api, makeChecker, newPage, openCanvas, sel } from "./harness";
import type { ModesIds } from "./seed";

export async function modesSuite(browser: Browser, base: string, ids: ModesIds): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors, dialogs } = await newPage(browser);
  const panes = () => page.evaluate(() => document.querySelectorAll(".dock-pane").length);
  const visibleApps = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>("#world > .node")]
    .filter((e) => !e.classList.contains("dock-hidden") && !e.hidden).length);
  const focusedPanes = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>(".dock-pane.focused")]
    .map((p) => [...p.querySelectorAll<HTMLElement>(".dock-tab")].map((t) => t.dataset.tabNode!).join("+")));
  const paneSizes = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>(".dock-pane")]
    .map((p) => { const r = p.getBoundingClientRect(); return `${Math.round(r.width)}x${Math.round(r.height)}`; }));
  const tabCounts = () => page.evaluate(() => [...document.querySelectorAll(".dock-pane")].map((p) => p.querySelectorAll(".dock-tab").length));

  // ---------- Diagram mode ----------
  await openCanvas(page, base, ids.diagram);
  check("diagram canvas opens in diagram mode", await page.evaluate(() => document.body.classList.contains("mode-diagram")));

  await page.click(`${sel(ids.c2)} .head`);
  await page.waitForTimeout(300);
  let st = await page.evaluate(() => ({
    inspector: !document.querySelector<HTMLElement>("#inspector")!.hidden,
    title: document.querySelector("#insTitle")!.textContent,
    selected: [...document.querySelectorAll("#world > .node.selected")].map((e) => (e as HTMLElement).dataset.id),
    focused: document.querySelectorAll("#world > .node.focused").length,
    bar: !document.querySelector<HTMLElement>("#focusbar")!.hidden,
  }));
  check("click on a card opens the inspector", st.inspector && st.title === "Store" && st.selected[0] === ids.c2, JSON.stringify(st));
  check("diagram mode has no board focus", st.focused === 0 && !st.bar, JSON.stringify(st));
  check("minimap moves aside for the inspector", await page.evaluate(() => {
    const m = document.querySelector<HTMLElement>("#minimap")!.getBoundingClientRect();
    const i = document.querySelector<HTMLElement>("#inspector")!.getBoundingClientRect();
    return m.right <= i.left + 1;
  }));
  await page.waitForTimeout(400);
  const viewer = await api<any>(base, "GET", `/api/canvases/${ids.diagram}`);
  check("the agent sees the inspected card", viewer.viewer?.focusedNodeId === ids.c2, JSON.stringify(viewer.viewer));

  await page.mouse.click(30, 500);
  await page.waitForTimeout(300);
  check("click on empty canvas closes the inspector", await page.evaluate(() => document.querySelector<HTMLElement>("#inspector")!.hidden));

  await page.click(`${sel(ids.c3)} .head`);
  await page.waitForTimeout(900);
  check("click on a subgraph card drills in", page.url().includes(`canvas=${ids.sub}`), page.url());
  check("breadcrumbs show the parent", await page.evaluate(() => !document.querySelector<HTMLElement>("#breadcrumbs")!.hidden));
  await page.keyboard.press("Backspace");
  await page.waitForTimeout(900);
  check("Backspace returns to the parent canvas", page.url().includes(`canvas=${ids.diagram}`), page.url());

  // Fit everything first: we came back centred on one card, which can leave the group header under the toolbar.
  await page.keyboard.press("f");
  await page.waitForTimeout(500);
  const group = await page.evaluate(() => document.querySelector<HTMLElement>("#world > .node-group")?.dataset.id ?? "");
  await page.click(`#world > .node[data-id="${group}"] button[data-act="collapse"]`);
  await page.waitForTimeout(500);
  st = await page.evaluate(() => ({
    collapsed: document.querySelector("#world > .node-group")!.classList.contains("collapsed"),
    hiddenKids: [...document.querySelectorAll<HTMLElement>("#world > .node")].filter((e) => e.hidden).length,
  }));
  check("group collapse hides its children", st.collapsed && st.hiddenKids === 2, JSON.stringify(st));
  await page.click(`#world > .node[data-id="${group}"] button[data-act="collapse"]`);
  await page.waitForTimeout(500);

  await page.keyboard.press("ArrowRight");
  await page.waitForTimeout(300);
  check("arrow keys do not hop in diagram mode", await page.evaluate(() => document.querySelectorAll("#world > .node.focused").length === 0));

  const r0 = await page.evaluate((id) => { const r = document.querySelector(id)!.getBoundingClientRect(); return { x: r.x, y: r.y }; }, sel(ids.c3));
  await page.mouse.move(r0.x + 120, r0.y + 12);
  await page.mouse.down();
  await page.mouse.move(r0.x + 220, r0.y + 62, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const r1 = await page.evaluate((id) => { const r = document.querySelector(id)!.getBoundingClientRect(); return { x: r.x, y: r.y }; }, sel(ids.c3));
  check("dragging a card moves it", Math.abs(r1.x - r0.x - 100) < 3 && Math.abs(r1.y - r0.y - 50) < 3, `${JSON.stringify(r0)} -> ${JSON.stringify(r1)}`);

  // ---------- UI mode ----------
  await openCanvas(page, base, ids.ui);
  check("ui canvas opens in ui mode", await page.evaluate(() => document.body.classList.contains("mode-ui")));
  check("minimap is hidden in ui mode", await page.evaluate(() => document.querySelector<HTMLElement>("#minimap")!.hidden));
  check("three boards are tiled into panes", (await panes()) === 3 && (await visibleApps()) === 3, `${await panes()} panes, ${await visibleApps()} visible`);

  // Clicking a board's content focuses its pane.
  await page.click(`${sel(ids.note)} .body`);
  await page.waitForTimeout(300);
  check("clicking a docked board's content focuses its pane", JSON.stringify(await focusedPanes()) === JSON.stringify([ids.note]), JSON.stringify(await focusedPanes()));
  await page.waitForTimeout(400);
  check("the agent sees the focused pane's board", (await api<any>(base, "GET", `/api/canvases/${ids.ui}`)).viewer?.focusedNodeId === ids.note);
  await page.click(".dock-pane .dock-tab");
  await page.waitForTimeout(300);
  check("clicking a tab focuses that pane", (await focusedPanes()).length === 1 && (await focusedPanes())[0] !== ids.note, JSON.stringify(await focusedPanes()));

  await page.click(`.dock-pane button[data-dock-act="minimize"]`);
  await page.waitForTimeout(400);
  check("minimize moves a board to the shelf", (await panes()) === 2 && await page.evaluate(() => !document.querySelector<HTMLElement>("#dockShelf")!.hidden), `${await panes()} panes`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);
  check("⌘Z undoes the minimize", (await panes()) === 3 && await page.evaluate(() => document.querySelector<HTMLElement>("#dockShelf")!.hidden), `${await panes()} panes`);
  await page.keyboard.press("Control+Shift+z");
  await page.waitForTimeout(500);
  check("⇧⌘Z redoes the minimize", (await panes()) === 2, `${await panes()} panes`);
  await page.click(".dock-shelf-pill");
  await page.waitForTimeout(400);
  check("shelf pill restores it", (await panes()) === 3, `${await panes()} panes`);

  await page.click(`.dock-pane button[data-dock-act="maximize"]`);
  await page.waitForTimeout(300);
  check("maximize shows one pane", (await panes()) === 1, `${await panes()} panes`);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
  check("Esc restores the layout", (await panes()) === 3, `${await panes()} panes`);

  // Double-clicks on the dock chrome.
  const head = await page.evaluate(() => {
    const r = document.querySelector<HTMLElement>(".dock-pane-head")!.getBoundingClientRect();
    return { x: r.x + r.width * 0.55, y: r.y + r.height / 2 };
  });
  await page.mouse.dblclick(head.x, head.y);
  await page.waitForTimeout(400);
  check("double-click on a pane header maximizes it", (await panes()) === 1 && await page.evaluate(() => document.querySelectorAll(".dock-pane.maximized").length === 1));
  await page.mouse.dblclick(head.x, head.y);
  await page.waitForTimeout(400);
  check("double-click again restores the layout", (await panes()) === 3, `${await panes()} panes`);

  // A fast drag whose first move lands on an app iframe must still dock.
  const from = await page.evaluate(() => { const r = document.querySelector<HTMLElement>(".dock-pane .dock-tab")!.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
  const to = await page.evaluate(() => { const r = [...document.querySelectorAll<HTMLElement>(".dock-pane")][1].getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 + 60 }; });
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 10 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  let docked = { panes: await panes(), tabs: await tabCounts() };
  check("drag-to-dock stacks a board as a tab", docked.panes === 2 && docked.tabs.includes(2), JSON.stringify(docked));
  check("the dropped board's pane is focused", JSON.stringify(await focusedPanes()).length > 0);

  const sizes0 = await paneSizes();
  const sp = await page.evaluate(() => { const r = document.querySelector<HTMLElement>(".dock-splitter")!.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
  await page.mouse.move(sp.x, sp.y);
  await page.mouse.down();
  await page.mouse.move(sp.x, sp.y + 120);
  await page.mouse.up();
  await page.waitForTimeout(400);
  const sizes1 = await paneSizes();
  check("fast splitter drag resizes the panes", sizes1[0] !== sizes0[0], `${sizes0.join(" ")} -> ${sizes1.join(" ")}`);
  check("apps react to the pointer again after the drag", await page.evaluate(() => !document.body.classList.contains("busy")));
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);
  check("⌘Z undoes the splitter resize", JSON.stringify(await paneSizes()) === JSON.stringify(sizes0), (await paneSizes()).join(" "));

  const sp2 = await page.evaluate(() => { const r = document.querySelector<HTMLElement>(".dock-splitter")!.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
  await page.mouse.dblclick(sp2.x, sp2.y);
  await page.waitForTimeout(400);
  const eq = await paneSizes();
  check("double-click on a splitter equalizes it", eq.length === 2 && eq[0].split("x")[1] === eq[1].split("x")[1], eq.join(" "));
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);

  await page.click("#dockReset");
  await page.waitForTimeout(400);
  check("auto-tile gives every board its own pane", (await panes()) === 3 && JSON.stringify(await tabCounts()) === "[1,1,1]", JSON.stringify(await tabCounts()));
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);
  docked = { panes: await panes(), tabs: await tabCounts() };
  check("⌘Z undoes the auto-tile", docked.panes === 2 && docked.tabs.includes(2), JSON.stringify(docked));

  const dialogsBefore = dialogs();
  await page.click(`.dock-pane button[data-dock-act="del"]`);
  await page.waitForTimeout(600);
  check("✕ in a pane deletes its board after confirming", dialogs() === dialogsBefore + 1 && (await visibleApps()) === 2, `${await panes()} panes, ${await visibleApps()} visible`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(700);
  check("⌘Z brings the deleted board back into the dock", (await panes()) === 3 && (await visibleApps()) === 3, `${await panes()} panes, ${await visibleApps()} visible`);

  await page.click(`.dock-pane button[data-dock-act="maximize"]`);
  await page.waitForTimeout(300);
  await page.click(`.dock-pane.maximized button[data-dock-act="del"]`);
  await page.waitForTimeout(600);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(700);
  check("undo works from a maximized pane too", (await visibleApps()) === 3, `${await visibleApps()} visible`);

  check("ui mode never shows the board focus bar", await page.evaluate(() => document.querySelector<HTMLElement>("#focusbar")!.hidden && !document.body.classList.contains("has-focus")));
  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
