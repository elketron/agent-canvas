// Node 22+. Reuse the live smoke test's Chrome process after stopping the server.
import { readFileSync } from 'node:fs';
import { once } from 'node:events';
import { pathToFileURL } from 'node:url';

const dir = process.argv[2];
const port = readFileSync(`${dir}/profile/DevToolsActivePort`, 'utf8').split('\n')[0];
const file = pathToFileURL(`${dir}/app.html`).href;
const tab = await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(file)}`, {
  method: 'PUT',
}).then(r => r.json());
const socket = new WebSocket(tab.webSocketDebuggerUrl);
await once(socket, 'open');
// The exported fixture starts with empty state. Only the Lua render function
// can set ready, and only the offline host writes that state to localStorage.
socket.send(JSON.stringify({
  id: 1, method: 'Runtime.evaluate', params: {
    awaitPromise: true,
    expression: `new Promise(resolve => {
      function check() {
        const key = Object.keys(localStorage).find(k => k.startsWith('agent-canvas:'));
        if (key && JSON.parse(localStorage[key]).nodes[0].state?.ready) resolve(true);
        else requestAnimationFrame(check);
      }
      check();
    })`,
  },
}));
const [message] = await once(socket, 'message');
socket.close();
if (JSON.parse(message.data).result?.result?.value !== true) throw Error(message.data);
console.log('Standalone HTML ran Lua and persisted state without a server');
