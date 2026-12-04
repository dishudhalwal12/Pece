#!/usr/bin/env bash
# Tauri dev server: rebuild the static WASM payload, then serve it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

bash scripts/build.sh
exec python3 -m http.server 1420 --bind 127.0.0.1 --directory dist
