// UML mode: the class diagram, state machines and sequences drawn from the model, dragging boxes,
// the inspector, generated code, and the agent's tools for building the model.
import type { Browser } from "playwright-core";
import { api, callMcp, makeChecker, mcpText, newPage, openCanvas } from "./harness";
import type { UmlIds } from "./seed";

export async function umlSuite(browser: Browser, base: string, ids: UmlIds): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors } = await newPage(browser);
  const count = (sel: string) => page.evaluate((s) => document.querySelectorAll(s).length, sel);
  const uml = () => api<any>(base, "GET", `/api/canvases/${ids.canvas}/uml`);
  const views = () => page.evaluate(() => [...document.querySelectorAll("#umlViews [data-uml-view]")]
    .map((b) => `${b.textContent?.replace(/\s+/g, " ").trim()}${b.classList.contains("active") ? " *" : ""}`));
  const inspector = () => page.evaluate(() => ({
    open: !document.querySelector<HTMLElement>("#inspector")!.hidden,
    badge: document.querySelector("#insBadge")!.textContent,
    title: document.querySelector("#insTitle")!.textContent,
    sub: document.querySelector("#insSub")!.textContent,
    body: document.querySelector("#insLinks")!.textContent ?? "",
  }));

  // ---------- class diagram ----------
  await openCanvas(page, base, ids.canvas, undefined, "#uml .uml-class");
  check("uml canvas opens in uml mode", await page.evaluate(() => document.body.classList.contains("mode-uml")));
  check("class boxes and relations are drawn", (await count("#uml .uml-class")) === 4 && (await count("#uml .uml-rel")) === 3,
    `${await count("#uml .uml-class")} classes, ${await count("#uml .uml-rel")} relations`);
  check("the class box shows stereotype, attributes and operations", await page.evaluate((id) => {
    const g = document.querySelector(`#uml .uml-class[data-id="${id}"]`)!;
    const text = g.textContent ?? "";
    return /«abstract»/.test(text) && /\+ id: string/.test(text) && /- note: string/.test(text) && /place\(item: Item, qty: number\): Order/.test(text);
  }, ids.order));
  check("relations are labelled", await page.evaluate(() => {
    const text = [...document.querySelectorAll("#uml .uml-rel")].map((g) => g.textContent).join("|");
    return /has/.test(text) && /0\.\.\*/.test(text);
  }));
  check("the bar offers the class diagram, the state machine and the sequence", JSON.stringify(await views()) === JSON.stringify(["Classes4 *", "States · Order2", "Sequence · Checkout2"]), JSON.stringify(await views()));

  await page.click(`#uml .uml-class[data-id="${ids.order}"] .uml-box`);
  await page.waitForTimeout(250);
  let ins = await inspector();
  check("clicking a class opens it in the inspector", ins.open && ins.title === "Order" && ins.badge === "class" && /«abstract»/.test(ins.sub)
    && /Attributes \(2\)/.test(ins.body) && /Operations \(2\)/.test(ins.body) && /Relations \(3\)/.test(ins.body), JSON.stringify(ins));
  check("the selected class is highlighted", await page.evaluate((id) => document.querySelector(`#uml .uml-class[data-id="${id}"]`)!.classList.contains("selected"), ids.order));

  const before = (await uml()).classes.find((c: any) => c.id === ids.order);
  const box = await page.locator(`#uml .uml-class[data-id="${ids.order}"] .uml-box`).boundingBox();
  await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await page.mouse.down();
  await page.mouse.move(box!.x + box!.width / 2 + 120, box!.y + box!.height / 2 + 90, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  const moved = (await uml()).classes.find((c: any) => c.id === ids.order);
  check("dragging a class box moves it in the model", Math.abs(moved.x - before.x - 120 / (await page.evaluate(() => 1)) ) > 0 && moved.x > before.x && moved.y > before.y, `${before.x},${before.y} -> ${moved.x},${moved.y}`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(600);
  const back = (await uml()).classes.find((c: any) => c.id === ids.order);
  check("⌘Z puts the box back", back.x === before.x && back.y === before.y, `${back.x},${back.y}`);
  await page.mouse.click(700, 800);
  await page.waitForTimeout(250);
  check("clicking the background closes the inspector", !(await inspector()).open);

  // ---------- state machine ----------
  await page.click('#umlViews [data-uml-view="1"]');
  await page.waitForTimeout(600);
  check("the state machine view shows states, the transition and the initial/final markers",
    (await count("#uml .uml-state")) === 2 && (await count("#uml .uml-trans")) === 1 && (await count("#uml .uml-initial")) === 1 && (await count("#uml .uml-final")) === 1,
    `${await count("#uml .uml-state")} states`);
  check("the transition is labelled event [guard] / action", await page.evaluate(() => /place \[valid\] \/ save\(\)/.test(document.querySelector("#uml .uml-trans")!.textContent ?? "")));
  check("the state box shows its entry action", await page.evaluate(() => /entry \/ init\(\)/.test(document.querySelector("#uml .uml-state")!.textContent ?? "")));
  const draft = (await uml()).states.find((s: any) => s.name === "Draft");
  await page.click(`#uml .uml-state[data-id="${draft.id}"]`);
  await page.waitForTimeout(250);
  ins = await inspector();
  check("clicking a state shows its actions and transitions", ins.open && ins.title === "Draft" && /state machine of Order/.test(ins.sub) && /entry \/ init\(\)/.test(ins.body) && /→ Placed on place/.test(ins.body), JSON.stringify(ins));

  // ---------- sequence ----------
  await page.click('#umlViews [data-uml-view="2"]');
  await page.waitForTimeout(600);
  check("the sequence view shows lifelines, messages and the fragment",
    (await count("#uml .uml-lifeline")) === 2 && (await count("#uml .uml-msg")) === 2 && (await count("#uml .uml-frag")) === 1);
  check("messages and the fragment guard are labelled", await page.evaluate(() => {
    const text = document.querySelector("#uml")!.textContent ?? "";
    return /place\(cart\)/.test(text) && /order/.test(text) && /alt/.test(text) && /\[ok\]/.test(text);
  }));
  await page.click("#uml .uml-lifeline .uml-box", { position: { x: 8, y: 8 } });
  await page.waitForTimeout(250);
  ins = await inspector();
  check("clicking a lifeline lists the messages", ins.open && ins.title === "Client" && /1\. Client → Order: place\(cart\)/.test(ins.body) && /2\. Order → Client: order \(return\)/.test(ins.body), JSON.stringify(ins));

  // ---------- generated code ----------
  await page.click("#umlCode");
  await page.waitForTimeout(400);
  let code = await page.evaluate(() => document.querySelector<HTMLTextAreaElement>("#cdCode")!.value);
  check("Code shows TypeScript for the model", await page.evaluate(() => document.querySelector<HTMLDialogElement>("#codeDlg")!.open)
    && /export abstract class Order extends Entity \{/.test(code) && /private note: string;/.test(code) && /lines: OrderLine\[\];/.test(code)
    && /export type OrderState = "Draft" \| "Placed";/.test(code));
  await page.click('#codeDlg [data-code-lang="python"]');
  await page.waitForTimeout(400);
  code = await page.evaluate(() => document.querySelector<HTMLTextAreaElement>("#cdCode")!.value);
  check("switching to Python regenerates", /class Order\(Entity\):/.test(code) && /_note: str/.test(code) && /order_transitions/.test(code));
  await page.click("#cdClose");

  // ---------- the agent builds the model ----------
  const created = mcpText(await callMcp(base, "uml_class", { canvas: ids.canvas, name: "Customer", attributes: ["name: string"], operations: ["greet(): string"] }));
  check("uml_class adds a class", /Created class "Customer"/.test(created), created);
  await page.click('#umlViews [data-uml-view="0"]');
  await page.waitForTimeout(700);
  check("the new class appears on the canvas live", (await count("#uml .uml-class")) === 5 && /Customer/.test(await page.evaluate(() => document.querySelector("#uml")!.textContent ?? "")));
  const related = mcpText(await callMcp(base, "uml_relation", { canvas: ids.canvas, from: "Customer", to: "Order", kind: "association", to_mult: "0..*" }));
  check("uml_relation relates two classes", /Created association Customer → Order/.test(related), related);
  await page.waitForTimeout(700);
  check("the new relation is drawn", (await count("#uml .uml-rel")) === 4);
  const model = JSON.parse(mcpText(await callMcp(base, "get_uml", { canvas: ids.canvas })));
  check("get_uml returns the model", model.classes.length === 5 && model.relations.length === 4 && model.states.length === 2 && model.sequences[0].messages.length === 2);
  const gen = mcpText(await callMcp(base, "uml_generate_code", { canvas: ids.canvas, language: "typescript" }));
  check("uml_generate_code returns TypeScript", /export class Customer/.test(gen) && /orders: Order\[\];/.test(gen), gen.split("\n")[0]);
  const removed = mcpText(await callMcp(base, "uml_class", { canvas: ids.canvas, name: "Customer", attributes: ["name: string", "email: string"] }));
  check("uml_class with the same name updates the class", /Updated class "Customer"/.test(removed) && (await uml()).classes.length === 5, removed);

  // Optional and grouped members are kept; a line that can't be read is named in the reply, not dropped silently.
  const partial = mcpText(await callMcp(base, "uml_class", { canvas: ids.canvas, name: "Customer", attributes: ["name: string", "nick?: string", "lat, lng: number", "addr.city: string"] }));
  check("uml_class lists the lines it could not read", /4 attribute\(s\)/.test(partial) && /Left out 1 line/.test(partial) && /- addr\.city: string/.test(partial), partial);
  await page.waitForTimeout(700);
  check("an optional attribute is drawn with ?", await page.evaluate(() => /\+ nick\?: string/.test(document.querySelector("#uml")!.textContent ?? "")));

  // A class can relate to itself: drawn as a loop.
  const self = mcpText(await callMcp(base, "uml_relation", { canvas: ids.canvas, from: "Customer", to: "Customer", kind: "aggregation", name: "refers", to_mult: "0..*" }));
  check("uml_relation accepts a class relating to itself", /Created aggregation Customer → Customer/.test(self), self);
  await page.waitForTimeout(700);
  const selfRel = (await uml()).relations.find((r: any) => r.from === r.to);
  check("the self-relation is drawn as a loop with its label", await page.evaluate((id) => {
    const g = document.querySelector(`#uml .uml-rel[data-id="${id}"]`);
    return Boolean(g?.querySelector("path.uml-edge")) && /refers/.test(g!.textContent ?? "");
  }, selfRel?.id));

  // uml_remove takes out any element.
  const gone = mcpText(await callMcp(base, "uml_remove", { canvas: ids.canvas, kind: "relation", id: selfRel?.id }));
  check("uml_remove removes a relation", /Removed aggregation/.test(gone) && !(await uml()).relations.some((r: any) => r.from === r.to), gone);
  const tId = (await uml()).transitions[0].id;
  const goneT = mcpText(await callMcp(base, "uml_remove", { canvas: ids.canvas, kind: "transition", id: tId }));
  check("uml_remove removes a transition", /Removed transition/.test(goneT) && (await uml()).transitions.length === 0, goneT);
  await page.waitForTimeout(500);

  // ---------- minimap and fit ----------
  await page.keyboard.press("f");
  await page.waitForTimeout(500);
  const mm = await page.evaluate(() => ({
    hidden: document.querySelector<HTMLElement>("#minimap")!.hidden,
    boxes: document.querySelectorAll("#minimapSvg rect.mm-node").length,
  }));
  check("the minimap shows the class boxes", !mm.hidden && mm.boxes === 5, JSON.stringify(mm));
  check("everything is on screen after F", await page.evaluate(() => [...document.querySelectorAll("#uml .uml-class")]
    .every((g) => {
      const r = g.getBoundingClientRect(), bar = document.querySelector("#umlbar")!.getBoundingClientRect().bottom;
      return r.left >= 0 && r.top >= bar && r.right <= innerWidth && r.bottom <= innerHeight;
    })));

  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
