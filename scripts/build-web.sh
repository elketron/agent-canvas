#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${WASI_SDK_PATH:?Set WASI_SDK_PATH to WASI SDK 34}"
target=wasm32-unknown-unknown
sdk="$WASI_SDK_PATH"
lib="$sdk/share/wasi-sysroot/lib/wasm32-wasip1"
export CC_wasm32_unknown_unknown="$sdk/bin/clang"
export AR_wasm32_unknown_unknown="$sdk/bin/llvm-ar"
export CFLAGS_wasm32_unknown_unknown=--target=wasm32-wasip1
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-Lnative=$lib/eh -Lnative=$lib -lstatic=c++abi -lstatic=unwind -lstatic=wasi-emulated-process-clocks -lstatic=c"

# Aether currently bundles its unrelated native terminal and Wayai clients into
# aether-components. Isolate those modules in a disposable copy, never the checkout.
deps="$PWD/target/web-deps"
src="${AETHER_DIR:-../aether}"
mkdir -p "$deps/components"
cp "$src/Cargo.toml" "$deps/"
for crate in aether-components aether-lua-ui; do
  cp -RT "$src/components/$crate" "$deps/components/$crate"
  sed -i '/^\[package\]/a workspace = "../.."' "$deps/components/$crate/Cargo.toml"
done
ui="$deps/components/aether-components"
sed -i -E '/^(pub )?mod (term[a-z_]*|wayai_view);/d; /^pub use (terminal|wayai_view)::/d' "$ui/src/lib.rs"
sed -i "/^\\[dependencies\\]/a egui.workspace = true\\n\\n[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]" "$ui/Cargo.toml"
cargo build --locked --release --lib -p canvas-ui --target "$target" \
  --config "patch.crates-io.aether-components.path=\"$ui\"" \
  --config "patch.crates-io.aether-lua-ui.path=\"$deps/components/aether-lua-ui\""
wasm-bindgen --target web --out-dir target/web --no-typescript \
  "target/$target/release/canvas_ui.wasm"
cp crates/canvas-ui/web/{index.html,wasi.js} target/web/
