#!/usr/bin/env bash
# Build a compact, R8-shrunk, signed ARM64 release APK for Pece at ~/Downloads/Pece-arm64.apk.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
if [ -z "${NDK_HOME:-}" ] && [ -d "$ANDROID_HOME/ndk" ]; then
  NDK_HOME="$(find "$ANDROID_HOME/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1)"
  export NDK_HOME
fi

echo "▸ cleaning stale non-arm64-v8a jniLibs"
rm -rf \
  src-tauri/gen/android/app/src/main/jniLibs/armeabi-v7a \
  src-tauri/gen/android/app/src/main/jniLibs/x86 \
  src-tauri/gen/android/app/src/main/jniLibs/x86_64

echo "▸ building release WASM frontend"
bash scripts/build.sh

echo "▸ building signed ARM64 release APK"
cargo tauri android build --apk --split-per-abi --target aarch64 --ci

APK_SRC="$(find src-tauri/gen/android/app/build/outputs/apk -type f -name '*arm64*release*.apk' | head -n 1)"
if [ -z "$APK_SRC" ] || [ ! -f "$APK_SRC" ]; then
  echo "error: arm64 release APK not found under src-tauri/gen/android/app/build/outputs/apk" >&2
  exit 1
fi

APK_OUT="$HOME/Downloads/Pece-arm64.apk"
cp "$APK_SRC" "$APK_OUT"

BYTES=$(wc -c < "$APK_OUT" | tr -d ' ')
MB=$(awk -v b="$BYTES" 'BEGIN { printf "%.2f MB", b / (1024 * 1024) }')
echo "✓ Exported signed ARM64 release APK: $APK_OUT ($MB, $BYTES bytes)"
