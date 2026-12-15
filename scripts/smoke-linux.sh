#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
scripts="$PWD/scripts"
tmp=$(mktemp -d)
cleanup() {
  if [[ -n ${browser:-} ]]; then kill "$browser" 2>/dev/null || true; fi
  if [[ -n ${server:-} ]]; then kill "$server" 2>/dev/null || true; fi
  wait || true
  # Chromium's subprocesses can still be flushing their profile on exit.
  rm -rf "$tmp" 2>/dev/null || { sleep 1; rm -rf "$tmp"; }
}
trap cleanup EXIT
for variant in desktop wsl; do
  tar -C "$tmp" -xzf "target/dist/agent-canvas-$variant-linux-x86_64.tar.gz"
done
"$tmp/agent-canvas-desktop-linux-x86_64/canvas-ui" --help >/dev/null
cd "$tmp/agent-canvas-wsl-linux-x86_64"
./canvas-server --port 4488 &
server=$!
url=http://127.0.0.1:4488
curl -fsS --retry 10 --retry-connrefused "$url/api/canvases" >/dev/null
id=$(curl -fsS --json '{"name":"Web smoke","mode":"ui"}' "$url/api/canvases" | jq -er .id)
curl -fsS --json @- "$url/api/canvases/$id/nodes" >/dev/null <<'JSON'
{
  "type":"ui", "title":"Smoke",
  "content":"function render(ui,canvas) ui.heading('Ready') if not canvas.state.get().ready then canvas.state.update({ready=true}) canvas.emit('browser-ready',{ok=true}) end end"
}
JSON
curl -fsS --json "{\"canvas\":\"$id\",\"format\":\"html\",\"file\":\"$tmp/app.html\"}" \
  "$url/api/bundles/save" >/dev/null
"${CHROME_BIN:-google-chrome}" --headless --enable-unsafe-swiftshader --no-first-run \
  --remote-debugging-port=0 --user-data-dir="$tmp/profile" "$url/?canvas=$id" >"$tmp/browser.log" 2>&1 &
browser=$!
for _ in {1..45}; do
  if curl -fsS "$url/api/ui-events?canvas=$id" | jq -e 'any(.[]; .type == "browser-ready" and .payload.ok)' >/dev/null; then
    echo "Packaged WASM editor ran Lua and sent a UI event"
    # Release the live editor's SSE connection before graceful shutdown.
    debug="http://127.0.0.1:$(head -1 "$tmp/profile/DevToolsActivePort")"
    tab=$(curl -fsS "$debug/json/list" | jq -er --arg url "$url/?canvas=$id" '.[] | select(.url == $url) | .id')
    curl -fsS -X PUT "$debug/json/new?about:blank" >/dev/null
    curl -fsS "$debug/json/close/$tab" >/dev/null
    kill "$server"
    wait "$server" || true
    unset server
    timeout 30 node "$scripts/smoke-offline.mjs" "$tmp"
    exit 0
  fi
  kill -0 "$browser" 2>/dev/null || break
  sleep 1
done
cat "$tmp/browser.log" >&2
exit 1
