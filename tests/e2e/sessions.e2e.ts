// Sessions: ?session=<id> scopes a workspace of canvases, for the browser and for the agent.
import type { Browser } from "playwright-core";
import { api, callMcp, makeChecker, mcpText, newPage } from "./harness";

export async function sessionsSuite(browser: Browser, base: string): Promise<number> {
  const { check, failures } = makeChecker();
  const { page, errors } = await newPage(browser, ["Alpha Board", "delta"]);
  const list = (session?: string) => api<any[]>(base, "GET", `/api/canvases${session === undefined ? "" : `?session=${encodeURIComponent(session)}`}`);
  const options = () => page.evaluate(() => [...document.querySelectorAll<HTMLOptionElement>("#canvasSel option")].map((o) => o.value));
  const open = async (url: string, ready = "#canvasSel option") => {
    await page.goto(url, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(ready, { state: "attached", timeout: 10000 });
    await page.waitForTimeout(800);
  };

  // The default workspace: one canvas, no session.
  const def = await api(base, "POST", "/api/canvases", { name: "Default Board" });

  // Opening ?session=alpha creates alpha's main canvas and shows only alpha's canvases.
  await open(`${base}/?session=alpha`);
  let url = new URL(page.url());
  check("?session=alpha opens that session's main canvas", url.searchParams.get("session") === "alpha" && url.searchParams.get("canvas") === "alpha-main", page.url());
  check("the session chip shows the workspace", await page.evaluate(() => !document.querySelector<HTMLElement>("#sessionChip")!.hidden && document.querySelector("#sessionChip")!.textContent === "session alpha"));
  check("only that session's canvases are listed", JSON.stringify(await options()) === JSON.stringify(["alpha-main"]), JSON.stringify(await options()));

  // Creating a canvas in the UI puts it in the session.
  await page.click("#newCanvas");
  await page.waitForTimeout(1000);
  const alpha = await list("alpha");
  check("a canvas created in the UI belongs to the session", alpha.length === 2 && alpha.some((c) => c.name === "Alpha Board" && c.session === "alpha"), JSON.stringify(alpha.map((c) => c.id)));
  check("the default workspace does not see it", !(await list()).some((c) => c.id.startsWith("alpha-")));

  // The agent works in the workspace of its own session.
  const note = mcpText(await callMcp(base, "create_note", { text: "hello from beta" }, { OPENCODE_SESSION_ID: "beta" }));
  check("an agent session gets its own main canvas and URL", /on canvas "beta-main"/.test(note) && /View: .*\?session=beta&canvas=beta-main/.test(note), note.split("\n")[0]);
  const beta = await list("beta");
  check("the note is in beta's workspace only", beta.length === 1 && beta[0].nodes === 1 && (await list("alpha")).every((c) => c.nodes === 0));

  await callMcp(base, "create_note", { text: "hi", session: "gamma" });
  check("an explicit session argument picks the workspace", (await list("gamma")).length === 1 && (await list("gamma"))[0].nodes === 1);

  const mine = mcpText(await callMcp(base, "list_canvases", {}, { OPENCODE_SESSION_ID: "beta" }));
  const all = mcpText(await callMcp(base, "list_canvases", { all_sessions: true }, { OPENCODE_SESSION_ID: "beta" }));
  check("list_canvases shows the session's canvases", /beta-main/.test(mine) && !/alpha-main/.test(mine), mine.split("\n")[0]);
  check("list_canvases all_sessions shows every workspace", /alpha-main/.test(all) && /beta-main/.test(all) && /gamma-main/.test(all) && /session=alpha/.test(all));
  check("the switcher index is session-scoped", (await api<any[]>(base, "GET", "/api/boards?session=beta")).length === 1
    && (await api<any[]>(base, "GET", "/api/boards")).every((b) => !/^(alpha|beta|gamma)-/.test(b.canvasId)));
  const sessions = await api<any[]>(base, "GET", "/api/sessions");
  check("/api/sessions lists the workspaces", sessions.find((s) => s.id === null)?.canvases >= 1
    && JSON.stringify(sessions.filter((s) => s.id !== null)) === JSON.stringify([{ id: "alpha", canvases: 2 }, { id: "beta", canvases: 1 }, { id: "gamma", canvases: 1 }]),
    JSON.stringify(sessions));

  // A browser in another session sees only that session.
  await open(`${base}/?session=beta`, "#world > .node");
  check("a browser in session beta sees only beta", JSON.stringify(await options()) === JSON.stringify(["beta-main"])
    && (await page.evaluate(() => document.querySelectorAll("#world > .node").length)) === 1);

  // A canvas link without the session param lands in the owning workspace.
  await open(`${base}/?canvas=alpha-main`);
  url = new URL(page.url());
  check("a canvas link without the session lands in its workspace", url.searchParams.get("session") === "alpha" && url.searchParams.get("canvas") === "alpha-main", page.url());

  // Switching session from the chip.
  await page.click("#sessionChip");
  await page.waitForTimeout(1200);
  url = new URL(page.url());
  check("the chip switches to another session", url.searchParams.get("session") === "delta" && url.searchParams.get("canvas") === "delta-main", page.url());

  // A browser in one session ignores activity in another, and follows its own.
  await callMcp(base, "create_note", { text: "alpha note", session: "alpha" });
  await open(`${base}/?session=alpha&canvas=alpha-main`, "#world > .node");
  const alphaNode = (await api<any>(base, "GET", "/api/canvases/alpha-main")).nodes[0].id;
  const betaNode = (await api<any>(base, "GET", "/api/canvases/beta-main")).nodes[0].id;
  const urlBefore = page.url();
  await callMcp(base, "create_note", { text: "for beta", session: "beta" });
  await callMcp(base, "focus", { node_id: betaNode, session: "beta" });
  await page.waitForTimeout(800);
  check("a browser ignores another session's activity", page.url() === urlBefore && (await page.evaluate(() => document.querySelectorAll(".toast").length)) === 0
    && (await page.evaluate(() => document.querySelectorAll("#world > .node").length)) === 1);
  await callMcp(base, "focus", { node_id: alphaNode, session: "alpha" });
  await page.waitForTimeout(800);
  check("…and follows a focus in its own session", await page.evaluate((id) => document.querySelector(`#world > .node[data-id="${id}"]`)!.classList.contains("focused"), alphaNode));

  // The default workspace still only has its own canvases (the bare URL opens "main", creating it if needed).
  await open(`${base}/`);
  const defaults = await options();
  check("the default workspace is unchanged", defaults.includes(def.id) && !defaults.some((id) => /^(alpha|beta|gamma|delta)-/.test(id))
    && await page.evaluate(() => document.querySelector<HTMLElement>("#sessionChip")!.hidden), `${page.url()} ${JSON.stringify(defaults)}`);

  check("no page errors", errors().length === 0, errors().join(" | "));
  await page.close();
  return failures();
}
