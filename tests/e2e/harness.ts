// Shared plumbing for the browser checks: a throwaway canvas server, a headless Chromium, and page helpers.
//
// These checks are opt-in (`bun run test:e2e`) because they need a Chromium binary and a real browser;
// `bun test` stays hermetic. Run them against a temporary data directory — never against your own canvases.
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright-core";

export const ROOT = join(import.meta.dir, "..", "..");
export const VIEWPORT = { width: 1440, height: 900 };

export type Checker = (label: string, ok: boolean, extra?: string) => void;

export function makeChecker() {
  let failures = 0;
  const check: Checker = (label, ok, extra = "") => {
    console.log(`${ok ? "PASS" : "FAIL"}  ${label}${extra ? `  — ${extra}` : ""}`);
    if (!ok) failures++;
  };
  return { check, failures: () => failures };
}

export async function api<T = any>(base: string, method: string, path: string, body?: unknown): Promise<T> {
  const r = await fetch(base + path, {
    method,
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(`${method} ${path}: ${(j as any).error ?? r.statusText}`);
  return j as T;
}

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = createServer();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address() as { port: number };
      srv.close(() => resolve(port));
    });
  });
}

export interface TestServer { base: string; dataDir: string; stop: () => Promise<void> }

/** Start src/server.ts on a free port with its own temporary data directory. */
export async function startServer(): Promise<TestServer> {
  const port = await freePort();
  const base = `http://127.0.0.1:${port}`;
  const dataDir = mkdtempSync(join(tmpdir(), "agent-canvas-e2e-"));
  const proc = Bun.spawn([process.execPath, join(ROOT, "src", "server.ts")], {
    cwd: ROOT,
    env: {
      ...process.env,
      CANVAS_PORT: String(port),
      CANVAS_DATA_DIR: join(dataDir, "canvases"),
      CANVAS_EVENTS_FILE: join(dataDir, "ui-events.json"),
    },
    stdout: "ignore",
    stderr: "inherit",
  });
  let up = false;
  for (let i = 0; i < 100 && !up; i++) {
    try { up = (await fetch(`${base}/api/canvases`)).ok; } catch {}
    if (!up) await Bun.sleep(50);
  }
  if (!up) {
    proc.kill();
    throw new Error(`canvas server did not start on ${base}`);
  }
  return {
    base,
    dataDir,
    stop: async () => {
      proc.kill();
      await proc.exited;
      rmSync(dataDir, { recursive: true, force: true });
    },
  };
}

const CHROMIUM_CANDIDATES = [
  process.env.CHROME_PATH,
  process.env.CANVAS_CHROMIUM_PATH,
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  "/usr/bin/google-chrome",
  "/usr/bin/google-chrome-stable",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
].filter((p): p is string => Boolean(p));

export async function launchBrowser(): Promise<Browser> {
  const executablePath = CHROMIUM_CANDIDATES.find((p) => existsSync(p));
  try {
    return await chromium.launch({
      headless: true,
      ...(executablePath ? { executablePath } : {}),
      args: ["--no-sandbox", "--disable-gpu"],
    });
  } catch (e: any) {
    throw new Error(
      `Could not launch Chromium for the browser checks: ${e?.message ?? e}\n` +
      `Install Chromium or Chrome, or set CHROME_PATH to its executable.`,
    );
  }
}

export interface TestPage {
  page: Page;
  /** Page errors and console errors, minus the optional CDN libs (marked / mermaid / fonts) failing to load. */
  errors: () => string[];
  /** Confirm/prompt dialogs are accepted automatically; this is how many were shown. */
  dialogs: () => number;
}

export async function newPage(browser: Browser, promptAnswers: string[] = []): Promise<TestPage> {
  const page = await browser.newPage({ viewport: VIEWPORT });
  const errors: string[] = [];
  let dialogs = 0;
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => { if (m.type() === "error") errors.push(`console: ${m.text()}`); });
  page.on("dialog", (d) => {
    dialogs++;
    // Prompts are answered from the queue (then with an empty string); confirms are accepted.
    if (d.type() === "prompt") d.accept(promptAnswers.shift() ?? "").catch(() => {});
    else d.accept().catch(() => {});
  });
  return {
    page,
    errors: () => errors.filter((e) => !/Failed to load resource|net::ERR|jsdelivr|fonts\.g/.test(e)),
    dialogs: () => dialogs,
  };
}

// ---- page helpers ---------------------------------------------------------------
export const sel = (id: string) => `#world > .node[data-id="${id}"]`;

export async function openCanvas(page: Page, base: string, canvas: string, node?: string, ready = "#world > .node") {
  await page.goto("about:blank");
  await page.goto(`${base}/?canvas=${encodeURIComponent(canvas)}${node ? `#node=${encodeURIComponent(node)}` : ""}`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(ready, { timeout: 10000 });
  await page.waitForTimeout(700);
}

export interface View { x: number; y: number; k: number }

export function viewOf(page: Page): Promise<View> {
  return page.evaluate(() => {
    const m = /translate\(([-\d.]+)px, ([-\d.]+)px\) scale\(([-\d.]+)\)/.exec(document.querySelector<HTMLElement>("#world")!.style.transform)!;
    return { x: +m[1], y: +m[2], k: +m[3] };
  });
}

export const near = (a: View, b: View) =>
  Math.abs(a.x - b.x) < 1 && Math.abs(a.y - b.y) < 1 && Math.abs(a.k - b.k) < 0.005;

export interface FocusState {
  focused: string[];
  dimmed: string[];
  bar: boolean;
  title: string;
  count: string;
  hash: string;
  hasFocus: boolean;
  hint: string;
}

export function focusState(page: Page): Promise<FocusState> {
  return page.evaluate(() => {
    const els = [...document.querySelectorAll<HTMLElement>("#world > .node")];
    return {
      focused: els.filter((el) => el.classList.contains("focused")).map((el) => el.dataset.id!),
      dimmed: els.filter((el) => el.classList.contains("dim")).map((el) => el.dataset.id!),
      bar: !document.querySelector<HTMLElement>("#focusbar")!.hidden,
      title: document.querySelector("#focusTitle")!.textContent ?? "",
      count: document.querySelector("#focusCount")!.textContent ?? "",
      hash: location.hash,
      hasFocus: document.body.classList.contains("has-focus"),
      hint: document.querySelector("#hint")!.textContent ?? "",
    };
  });
}

export interface Rect { x: number; y: number; w: number; h: number }

export function rectOf(page: Page, id: string): Promise<Rect> {
  return page.evaluate((id) => {
    const r = document.querySelector<HTMLElement>(`#world > .node[data-id="${id}"]`)!.getBoundingClientRect();
    return { x: r.x, y: r.y, w: r.width, h: r.height };
  }, id);
}

/** A screen point that is bare canvas (no board under it). */
export function emptyPoint(page: Page): Promise<{ x: number; y: number }> {
  return page.evaluate(() => {
    for (let y = 120; y < innerHeight - 120; y += 20) {
      for (let x = 20; x < innerWidth - 20; x += 20) {
        const el = document.elementFromPoint(x, y);
        if (el && el.id === "viewport") return { x, y };
      }
    }
    throw new Error("no empty canvas point found");
  });
}

export const nodeIds = (page: Page) => page.evaluate(() => [...document.querySelectorAll<HTMLElement>("#world > .node")].map((e) => e.dataset.id!));

/** The text of an MCP tool result. */
export const mcpText = (blocks: Array<{ type: string; text?: string }>) => blocks.map((b) => b.text ?? "").join("\n");

/** Call one MCP tool against a running canvas server and return its content blocks. Extra env is merged in (e.g. OPENCODE_SESSION_ID). */
type McpContent = Array<{ type: string; text?: string; data?: string; mimeType?: string }>;

/**
 * One long-lived MCP server for several calls, as a host keeps it: calls may overlap, and each can carry
 * the calling session in _meta["composer/session"]. close() stops the process.
 */
export async function mcpProcess(base: string) {
  const proc = Bun.spawn([process.execPath, join(ROOT, "src", "mcp.ts")], {
    cwd: ROOT, env: { ...process.env, CANVAS_URL: base }, stdin: "pipe", stdout: "pipe", stderr: "ignore",
  });
  const waiting = new Map<number, (msg: any) => void>();
  let nextId = 1;
  (async () => {
    const reader = proc.stdout.getReader();
    const decoder = new TextDecoder();
    let buf = "";
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return;
      buf += decoder.decode(value, { stream: true });
      let nl: number;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        if (!line) continue;
        const msg = JSON.parse(line);
        waiting.get(msg.id)?.(msg);
        waiting.delete(msg.id);
      }
    }
  })();
  const request = (method: string, params: object) => {
    const id = nextId++;
    const answer = new Promise<any>((resolve, reject) => {
      waiting.set(id, resolve);
      setTimeout(() => reject(new Error(`MCP ${method} did not answer within 15s`)), 15000);
    });
    proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    proc.stdin.flush();
    return answer;
  };
  await request("initialize", { protocolVersion: "2025-06-18" });
  return {
    async call(name: string, args: Record<string, unknown>, session?: string): Promise<McpContent> {
      const msg = await request("tools/call", { name, arguments: args, ...(session ? { _meta: { "composer/session": session } } : {}) });
      if (msg.error) throw new Error(`${name}: ${msg.error.message}`);
      return msg.result.content;
    },
    close: () => proc.kill(),
  };
}

export async function callMcp(base: string, name: string, args: Record<string, unknown>, env: Record<string, string> = {}): Promise<Array<{ type: string; text?: string; data?: string; mimeType?: string }>> {
  const proc = Bun.spawn([process.execPath, join(ROOT, "src", "mcp.ts")], {
    cwd: ROOT,
    env: { ...process.env, CANVAS_URL: base, ...env },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "ignore",
  });
  const send = (msg: object) => {
    proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
    proc.stdin.flush();
  };
  const reader = proc.stdout.getReader();
  const decoder = new TextDecoder();
  let buf = "";
  const timeout = Bun.sleep(15000).then(() => { throw new Error(`MCP tool ${name} did not answer within 15s`); });
  try {
    send({ id: 0, method: "initialize", params: { protocolVersion: "2025-06-18" } });
    send({ id: 1, method: "tools/call", params: { name, arguments: args } });
    for (;;) {
      const { value, done } = await Promise.race([reader.read(), timeout]);
      if (done) throw new Error(`MCP server exited before answering ${name}`);
      buf += decoder.decode(value, { stream: true });
      let nl: number;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        if (!line.trim()) continue;
        const msg = JSON.parse(line);
        if (msg.id !== 1) continue;
        if (msg.error) throw new Error(`${name}: ${msg.error.message}`);
        return msg.result.content as Array<{ type: string; text?: string; data?: string; mimeType?: string }>;
      }
    }
  } finally {
    proc.kill();
  }
}
