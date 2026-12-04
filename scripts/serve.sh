#!/usr/bin/env bash
# Phase-1 visual preview. Build first, then browse http://127.0.0.1:8000/?preview=1
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

bash scripts/build.sh
exec python3 -m http.server 8000 --bind 127.0.0.1 --directory dist
