// Browser checks against a real canvas server and a headless Chromium.
//
//   bun run test:e2e
//
// Uses a throwaway data directory and a free port, so it never touches your own canvases.
// Needs a Chromium/Chrome binary (set CHROME_PATH if it is not in a standard location).
import { launchBrowser, startServer } from "./harness";
import { seedFocus, seedModes } from "./seed";
import { focusSuite } from "./focus.e2e";
import { modesSuite } from "./modes.e2e";
import { annotSuite } from "./annot.e2e";
import { umlSuite } from "./uml.e2e";
import { sessionsSuite } from "./sessions.e2e";
import { sharedSuite } from "./shared.e2e";
import { touchSuite } from "./touch.e2e";
import { seedUml } from "./seed";

const started = Date.now();
const server = await startServer();
const browser = await launchBrowser();
let failures = 0;
try {
  console.log(`canvas server: ${server.base}  (data: ${server.dataDir})\n`);
  console.log("— board mode: focus, switcher, minimap, undo —");
  failures += await focusSuite(browser, server.base, await seedFocus(server.base));
  console.log("\n— annotations: pin, draw, send to the agent —");
  failures += await annotSuite(browser, server.base, await seedFocus(server.base));
  console.log("\n— diagram & ui modes —");
  failures += await modesSuite(browser, server.base, await seedModes(server.base));
  console.log("\n— uml mode: class diagram, state machine, sequence, code —");
  failures += await umlSuite(browser, server.base, await seedUml(server.base));
  console.log("\n— sessions: ?session=<id> workspaces —");
  failures += await sessionsSuite(browser, server.base);
  console.log("\n— shared ui state & .acanvas bundles —");
  failures += await sharedSuite(browser, server.base);
  console.log("\n— touch: pan, pinch-zoom and apps on a phone —");
  failures += await touchSuite(browser, server.base);
} finally {
  await browser.close();
  await server.stop();
}

console.log(failures
  ? `\n${failures} check(s) FAILED in ${((Date.now() - started) / 1000).toFixed(1)}s`
  : `\nAll e2e checks passed in ${((Date.now() - started) / 1000).toFixed(1)}s`);
process.exit(failures ? 1 : 0);
