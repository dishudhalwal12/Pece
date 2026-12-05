<div align="center">
  <img src="assets/app-icons/default-dark/icon.svg" alt="Pece icon" width="72" />
  <h1>Pece</h1>
  <p>Local-first UPI expense tracker and spending assistant for Android and iOS.</p>
  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-black.svg" alt="License: MIT" /></a>
    <img src="https://img.shields.io/badge/Platform-Android%20%7C%20iOS-black.svg" alt="Platform: Android / iOS" />
    <a href="https://github.com/dishudhalwal12/Pece/releases/latest"><img src="https://img.shields.io/github/v/release/dishudhalwal12/Pece?color=black&label=Release" alt="Release version" /></a>
    <a href="https://github.com/dishudhalwal12/Pece/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/dishudhalwal12/Pece/ci.yml?color=black&label=CI" alt="CI status" /></a>
  </p>
</div>

## What Pece Does

- Tracks Indian UPI and bank SMS alerts on-device using Android `NotificationListenerService` and optional SMS inbox sync.
- Scans NPCI-signed merchant and P2P UPI QR codes via Google Play Services Code Scanner and launches your preferred UPI app directly (PhonePe, GPay, Paytm, or BHIM).
- Separates everyday expenses from investments (Groww, Zerodha, MF SIPs) and self-transfers, detects UPI AutoPay mandates as reminders instead of debits, and filters out OTPs and loan spam locally.
- Imports Indian bank statements (CSV and PDF), learns local shopkeepers and VPAs after one edit, and runs a local multi-agent spending assistant with explicit human approval before any write.
- Stores everything locally in SQLite (`pece.db`). No bank logins, no account aggregator credentials, no cloud lock-in.

## Tech Stack

| Layer | Technology | Role |
| --- | --- | --- |
| Core logic & parser | Rust (`pece-core`) | Indian SMS/UPI parser, DLT normalization, mandate lifecycle, classifier, multi-agent loop |
| Frontend UI | Rust/WASM (`wasm-bindgen`) + HTML/CSS | Wallet, Activity, Budgets, and AI views plus modal sheets |
| Mobile shell & storage | Tauri v2 + bundled SQLite (`rusqlite`) | App runtime, IPC commands, persistent local `pece.db` store |
| Android native bridge | Kotlin (`pece-native`) | `NotificationListenerService`, SMS sync, Play Services QR Scanner, UPI intents, haptics |

## Download (Android APK)

Download the signed ARM64 APK from the [latest GitHub Release](https://github.com/dishudhalwal12/Pece/releases/latest).

On Android 13 to 15, sideloaded apps start with restricted permissions:
1. Open Android **Settings -> Apps -> Pece -> top-right menu (3 dots) -> Allow restricted settings**.
2. In Pece, open **Add Account -> Auto-Track UPI** and grant **Notification Access**.
3. Optionally tap **Sync Bank SMS (30 days)** to backfill recent transaction alerts.

## Project Layout

```text
pece-core/     Pure Rust ledger engine, Indian SMS/CSV/PDF parser, classifier, and corpus tests
src/           Rust/WASM frontend views, sheets, store hydration, and AI bridge
src-tauri/     Tauri v2 shell, rusqlite persistence (pece.db), and generated mobile targets
pece-native/   Tauri v2 Android Kotlin plugin (SMS/notification listener, QR scanner, UPI intents)
assets/        App icons and static UI fonts/media
scripts/       Build scripts for WASM dist/, signed ARM64 release APK, and local serving
```

## Local Development

### Prerequisites

- Rust toolchain (`rustup`, `cargo`) with `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`)
- `wasm-bindgen-cli` (`cargo install wasm-bindgen-cli`)
- Tauri CLI v2 (`cargo install tauri-cli`)
- For Android builds: Android SDK, NDK, and `aarch64-linux-android` Rust target
- For iOS builds on macOS: Xcode, CocoaPods, and `aarch64-apple-ios-sim` Rust target

### Commands

```bash
# Run core parser, engine, and 61-case Indian SMS corpus tests
cargo test --manifest-path pece-core/Cargo.toml

# Run SQLite database roundtrip tests
cargo test --manifest-path src-tauri/Cargo.toml --lib

# Build and stage the release WASM bundle in dist/
bash scripts/build.sh

# Build the signed lean ARM64 Android APK (exported to ~/Downloads/Pece-arm64.apk)
bash scripts/build-android-apk.sh

# Run on iOS Simulator (macOS)
cargo tauri ios dev
```

## Privacy & Current Limits

- All parsing, SQLite storage, spam filtering, and vendor learning run locally on the device (`pece.db`). Gemini API calls are opt-in only and strip raw account numbers and SMS bodies beforehand.
- Background SMS and notification auto-tracking runs on Android only because iOS does not expose incoming bank SMS or third-party app notifications to third-party apps.
- Unsigned P2P UPI QR or intent payments launched from third-party apps may be declined by PhonePe or some PSPs depending on bank fraud and transaction-limit risk rules; signed merchant QR payloads are forwarded verbatim.

## License

Licensed under the [MIT License](LICENSE).
