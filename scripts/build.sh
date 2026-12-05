#!/usr/bin/env bash
# Build the Rust/WASM frontend and stage the exact static payload Tauri ships.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "error: wasm-bindgen CLI not found in PATH" >&2
  exit 1
fi

echo "▸ compiling kacx-ui → wasm32-unknown-unknown"
cargo build --release --target wasm32-unknown-unknown --quiet

echo "▸ binding wasm"
rm -rf dist
mkdir -p dist/wasm
wasm-bindgen \
  --target web \
  --out-dir dist/wasm \
  --out-name kacx \
  target/wasm32-unknown-unknown/release/kacx_ui.wasm

if command -v wasm-opt >/dev/null 2>&1; then
  echo "▸ optimizing wasm with wasm-opt -Oz"
  wasm-opt -Oz dist/wasm/kacx_bg.wasm -o dist/wasm/kacx_bg.wasm
fi

echo "▸ staging interface"
cp index.html styles.css boot.js dist/
cp -R assets dist/assets

echo "✓ Pece staged in dist/"
du -sh dist
