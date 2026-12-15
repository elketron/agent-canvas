#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# tar preserves executable bits through GitHub Actions artifact downloads.
out="$PWD/target/dist"
mkdir -p "$out"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
for variant in wsl desktop; do
  name="agent-canvas-$variant-linux-x86_64"
  dir="$stage/$name"
  mkdir "$dir"
  cp target/release/{canvas-server,canvas-mcp,canvas-demo} LICENSE README.md "$dir/"
  if [[ $variant == wsl ]]; then
    mkdir "$dir/web"
    cp target/web/{index.html,wasi.js,canvas_ui.js,canvas_ui_bg.wasm} "$dir/web/"
  else
    cp target/release/canvas-ui "$dir/"
    mkdir "$dir/offline"
    cp target/web/{wasi.js,canvas_ui.js,canvas_ui_bg.wasm} "$dir/offline/"
  fi
  tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
done
