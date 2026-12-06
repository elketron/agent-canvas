// Annotation checks: pin comments and draw on the canvas, undo, send to the agent, and the agent's side of the loop.
import type { Browser } from "playwright-core";
import { api, callMcp, makeChecker, mcpText, newPage, openCanvas, rectOf, sel } from "./harness";
import type { FocusIds } from "./seed";

export async function annotSuite(browser: Browser, base: string, ids: FocusIds): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors } = await newPage(browser);
  const annots = () => api<any[]>(base, "GET", `/api/canvases/${ids.canvas}/annotations?status=all`);
  const canvas = () => api<any>(base, "GET", `/api/canvases/${ids.canvas}`);
  const centre = async (id: string) => { const r = await rectOf(page, id); return { x: r.x + r.w / 2, y: r.y + r.h / 2 }; };
  const drag = async (from: { x: number; y: number }, to: { x: number; y: number }) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 8 });
    await page.mouse.up();
    await page.waitForTimeout(350);
  };
  const dialogOpen = () => page.evaluate(() => document.querySelector<HTMLDialogElement>("#annotDlg")!.open);
  const pins = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>("#pins [data-ann]")]
    .map((p) => ({ id: p.dataset.ann!, cls: p.className, left: parseFloat(p.style.left), top: parseFloat(p.style.top), title: p.title })));

  await openCanvas(page, base, ids.canvas);

  // ---------- annotate mode + pin ----------
  await page.keyboard.press("a");
  await page.waitForTimeout(200);
  check("A enters annotate mode", await page.evaluate(() => document.body.classList.contains("annotating") && !document.querySelector<HTMLElement>("#annotbar")!.hidden));
  check("pin is the default tool", await page.evaluate(() => document.querySelector("[data-ann-tool=pin]")!.classList.contains("active")));

  let c = await centre(ids.a);
  await page.mouse.click(c.x, c.y);
  await page.waitForTimeout(350);
  check("clicking with the pin tool opens the comment dialog", await dialogOpen());
  await page.keyboard.type("Make the button bigger");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  let list = await annots();
  let pin = list[0];
  check("the pin is saved on the board it was placed on", list.length === 1 && pin.kind === "pin" && pin.text === "Make the button bigger" && pin.nodeId === ids.a && pin.status === "open", JSON.stringify(pin));
  check("the pin is drawn at the click point", (await pins()).length === 1 && Math.abs((await pins())[0].left - pin.ax) < 1 && Math.abs((await pins())[0].top - pin.ay) < 1, JSON.stringify(await pins()));
  check("the dialog closed", !(await dialogOpen()));

  // ---------- pen, box, arrow ----------
  await page.keyboard.press("b");
  c = await centre(ids.b);
  await drag({ x: c.x - 60, y: c.y - 30 }, { x: c.x + 60, y: c.y + 30 });
  list = await annots();
  const stroke = list.find((a) => a.kind === "stroke");
  check("the pen saves a stroke anchored to its board", stroke && stroke.nodeId === ids.b && stroke.points.length >= 8, stroke ? `${stroke.points.length / 2} points` : "missing");
  check("the stroke is drawn", await page.evaluate(() => document.querySelectorAll("#annots polyline.ann-stroke").length === 1));

  await page.keyboard.press("x");
  await drag({ x: c.x - 80, y: c.y - 60 }, { x: c.x + 40, y: c.y + 20 });
  const rect = (await annots()).find((a) => a.kind === "rect");
  check("the box tool saves a rectangle", rect && rect.nodeId === ids.b && rect.w > 100 && rect.h > 50, rect ? `${rect.w}x${rect.h}` : "missing");

  await page.keyboard.press("r");
  await drag({ x: c.x - 100, y: c.y + 80 }, { x: c.x + 100, y: c.y + 100 });
  const arrow = (await annots()).find((a) => a.kind === "arrow");
  check("the arrow tool saves an arrow", arrow && arrow.nodeId === ids.b && arrow.dx > 100, arrow ? `dx=${arrow.dx} dy=${arrow.dy}` : "missing");

  await page.keyboard.press("t");
  const empty = await page.evaluate(() => {
    for (let y = 620; y < 760; y += 10) for (let x = 700; x < 1100; x += 10) {
      if (document.elementFromPoint(x, y)?.id === "viewport") return { x, y };
    }
    return null;
  });
  await page.mouse.click(empty!.x, empty!.y);
  await page.waitForTimeout(350);
  await page.keyboard.type("hello");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  const label = (await annots()).find((a) => a.kind === "text");
  check("the text tool saves a label where there is no board", label && label.text === "hello" && !label.nodeId && label.ax === Math.round(empty!.x / 0.4253 - 113), JSON.stringify(label));
  check("the label is drawn", await page.evaluate(() => document.querySelectorAll("#pins .ann-label").length === 1));

  // ---------- colour ----------
  await page.click('[data-ann-color="#7ab4e8"]');
  await page.keyboard.press("p");
  c = await centre(ids.e);
  await page.mouse.click(c.x, c.y);
  await page.waitForTimeout(350);
  await page.keyboard.type("blue pin");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  const blue = (await annots()).find((a) => a.text === "blue pin");
  check("the colour swatch applies to the next mark", blue?.color === "#7ab4e8" && blue.nodeId === ids.e, JSON.stringify(blue));
  check("two pins are numbered", (await pins()).filter((p) => p.cls.startsWith("pin")).length === 2);
  check("the send button counts unsent marks", await page.evaluate(() => document.querySelector("#annCount")!.textContent === "(6)" && !document.querySelector<HTMLButtonElement>("#annSend")!.disabled));

  // ---------- undo / redo of marks ----------
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(400);
  check("⌘Z removes the last mark", (await annots()).length === 5 && !(await annots()).some((a) => a.text === "blue pin"));
  await page.keyboard.press("Control+Shift+z");
  await page.waitForTimeout(400);
  check("⇧⌘Z brings it back", (await annots()).length === 6);

  // ---------- leaving annotate mode ----------
  await page.keyboard.press("Escape");
  await page.waitForTimeout(200);
  check("Esc leaves annotate mode", await page.evaluate(() => !document.body.classList.contains("annotating") && document.querySelector<HTMLElement>("#annotbar")!.hidden));
  await page.click(`${sel(ids.n)} .head`);
  await page.waitForTimeout(500);
  check("boards are interactive again", await page.evaluate((id) => document.querySelector(`#world > .node[data-id="${id}"]`)!.classList.contains("focused"), ids.n));
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);

  // ---------- marks follow their board ----------
  const before = (await pins()).find((p) => p.title === "Make the button bigger")!;
  const r0 = await rectOf(page, ids.a);
  await page.mouse.move(r0.x + 40, r0.y + 6);
  await page.mouse.down();
  await page.mouse.move(r0.x + 140, r0.y + 56, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(600);
  const after = (await pins()).find((p) => p.title === "Make the button bigger")!;
  const moved = Math.hypot(after.left - before.left, after.top - before.top);
  check("a pin moves with its board", moved > 100, `moved ${Math.round(moved)} canvas px`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(500);

  // ---------- clicking a pin ----------
  await page.click('#pins .pin');
  await page.waitForTimeout(250);
  check("clicking a pin opens its comment", await dialogOpen() && await page.evaluate(() => document.querySelector<HTMLTextAreaElement>("#adText")!.value === "Make the button bigger"
    && /Login screen/.test(document.querySelector("#adWhere")!.textContent ?? "")));
  await page.click("#adCancel");
  await page.waitForTimeout(200);

  // ---------- send to the agent ----------
  await page.keyboard.press("a");
  await page.waitForTimeout(200);
  await page.click("#annSend");
  await page.waitForTimeout(250);
  check("Send opens a summary of what will be sent", await page.evaluate(() => document.querySelector<HTMLDialogElement>("#sendDlg")!.open && /6 marks on 3 boards/.test(document.querySelector("#sdSummary")!.textContent ?? "")),
    await page.evaluate(() => document.querySelector("#sdSummary")!.textContent ?? ""));
  await page.keyboard.type("please do these");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(600);
  list = await annots();
  const batch = (await canvas()).annotationBatches?.at(-1);
  check("all unsent marks are marked as sent", list.length === 6 && list.every((a) => a.status === "sent"), list.map((a) => a.status).join(","));
  check("the batch records the ids and the note", batch && batch.annotationIds.length === 6 && batch.message === "please do these", JSON.stringify(batch));
  check("nothing left to send", await page.evaluate(() => document.querySelector<HTMLButtonElement>("#annSend")!.disabled && document.querySelector("#annCount")!.textContent === ""));
  check("sent marks are drawn quieter", await page.evaluate(() => document.querySelectorAll("#pins .ann-sent").length === 3
    && document.querySelectorAll("#annots .ann-stroke.ann-sent, #annots .ann-rect.ann-sent, #annots .ann-line.ann-sent").length === 3));

  // ---------- the agent's side ----------
  const seen = mcpText(await callMcp(base, "get_annotations", { canvas: ids.canvas, batch_id: batch.id }));
  check("the agent reads the batch", /6 annotation\(s\)/.test(seen) && /Make the button bigger/.test(seen) && /on "Login screen"/.test(seen) && /pen stroke/.test(seen) && /box \d+x\d+/.test(seen) && /arrow to/.test(seen), seen.split("\n")[0]);
  const withImage = await callMcp(base, "get_annotations", { canvas: ids.canvas, batch_id: batch.id, include_image: true });
  const img = withImage.find((b) => b.type === "image");
  check("include_image returns a PNG of the marked area", !!img && img.mimeType === "image/png" && (img.data ?? "").startsWith("iVBOR") && (img.data ?? "").length > 20000
    && /The image shows the marked area/.test(mcpText(withImage)), `${img?.mimeType} ${Math.round((img?.data?.length ?? 0) / 1024)} KB`);
  const all = mcpText(await callMcp(base, "get_annotations", { canvas: ids.canvas, status: "all" }));
  check("status=all includes everything", /6 annotation\(s\)/.test(all));

  const resolved = mcpText(await callMcp(base, "resolve_annotations", { ids: list.map((a) => a.id), reply: "done, all six" }));
  await page.waitForTimeout(800);
  check("the agent resolves the marks", /Resolved 6/.test(resolved), resolved);
  check("resolved marks disappear from the canvas", await page.evaluate(() => document.querySelectorAll("#pins [data-ann]").length === 0 && document.querySelector("#annots").children.length === 0));
  check("nothing active is left for the agent", /No open or sent annotations/.test(mcpText(await callMcp(base, "get_annotations", { canvas: ids.canvas }))));

  // ---------- a deleted board leaves its marks where they were ----------
  if (!(await page.evaluate(() => document.body.classList.contains("annotating")))) await page.keyboard.press("a");
  await page.waitForTimeout(200);
  await page.keyboard.press("p");
  c = await centre(ids.e);
  await page.mouse.click(c.x, c.y);
  await page.waitForTimeout(350);
  await page.keyboard.type("on a board that goes away");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  const orphan = (await annots()).find((a) => a.text === "on a board that goes away");
  await page.keyboard.press("Escape");
  await page.click(`${sel(ids.e)} button[data-act="del"]`);
  await page.waitForTimeout(700);
  const still = (await annots()).find((a) => a.id === orphan.id);
  check("deleting the board keeps the mark, unanchored, where it was", still && !still.nodeId && still.ax === orphan.ax && still.ay === orphan.ay, JSON.stringify(still));
  check("the mark is still on screen", (await pins()).some((p) => p.id === orphan.id));

  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
