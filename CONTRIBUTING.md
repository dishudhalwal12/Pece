# Contributing to Pece

Thanks for helping improve Pece.

## Development Workflow

1. Fork or branch from `main` (for example `feat/your-change` or `fix/issue-name`).
2. Keep pull requests focused on one change or fix.
3. Run the core test suites before opening a PR:

```bash
cargo test --manifest-path pece-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo check --target wasm32-unknown-unknown
```

4. If you modify the SMS parser or bank classifier, add matching test cases in `pece-core/tests/indian_sms_corpus.rs` with anonymized payloads.

## Commit & Repo Hygiene

- Never commit build outputs (`target/`, `dist/`, `*.apk`, `*.aab`, `*.ipa`), `.env` files, or Android keystores (`*.keystore`, `*.jks`, `keystore.properties`).
- Keep UI layout behavior and native permissions cleanly scoped and tested on a simulator or physical device when modifying `src/`, `src-tauri/`, or `pece-native/`.
