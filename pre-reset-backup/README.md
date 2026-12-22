# Pre-reset backup — Pece (Kacx) — 2026-12-22

Snapshot of the ignored (untracked by the Pece repo) folders from the main
checkout at `~/Downloads/Kacx` on Dishu's Mac mini, taken before resetting
the machine so nothing from Pece is lost. Committed only on branch
`dishudhalwal12/backup` — `main` is unchanged.

## Contents

- `kharch-ref/` — copy of `~/Downloads/Kacx/.kharch-ref/` (excluding its
  nested `.git/`, whose history already lives at
  github.com/Vishi2006/Kharch, branches `main`, `Kharch-2.0`,
  `migrate_pwa_to_flutter`). The mobile app folder is
  `kharch-ref/kharch_mobile/` (Flutter app: `lib/`, `android/`, `assets/`,
  `pubspec.yaml`).
- `refs/` — copy of `~/Downloads/Kacx/.refs/` (design reference image `4.png`).
- `work/` — copy of `~/Downloads/Kacx/.work/` (Pece UI screenshots/QA
  captures and helper scripts, Dec 2026; `*.log`/`*.pid` excluded).

## Deliberately excluded (regenerable build output)

`target/`, `src-tauri/target/`, `pece-*/target/`, `src-tauri/gen/*/build/`,
`src-tauri/gen/apple/Externals/`, `.gradle/`, `dist/`, nested `.git/`
directories, `.DS_Store`. These rebuild from the tracked source on `main`
(e.g. `tauri android build`, `cargo build`). No `.env`, keystore, or secret
files were found in the copied folders (only `.env.example` placeholders)
and none were copied.

## Restore after reset

```sh
gh repo clone dishudhalwal12/Pece -- --branch dishudhalwal12/backup
# the mobile folder is then at: <clone>/pre-reset-backup/kharch-ref/kharch_mobile
```
