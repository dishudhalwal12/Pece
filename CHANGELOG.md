# Changelog

All notable changes to Pece are documented in this file.

## [0.2.0] - 2026-12-05

### Added
- Local-first Rust core (`pece-core`) with bundled SQLite persistence (`pece.db`) via Tauri v2 and `rusqlite`.
- Indian bank SMS, UPI alert, CSV statement, and PDF statement parser with DLT header normalization (`AX-SBIPSG-T`, `VM-HDFCBK-S`, etc.), UTR deduplication, and cross-source PhonePe/GPay merge.
- UPI AutoPay mandate lifecycle engine tracking creation, pre-debit reminders, pauses, cancellations, and execution without false balance deductions.
- Investment isolation for Groww, Zerodha, MF SIPs, NPS, and PPF alongside separate handling for incoming payouts, reversals, and refunds.
- Local privacy guard blocking OTPs, `-P` promo senders, numeric shortcodes, phishing URLs, collect requests, and loan spam before database storage.
- Android native bridge (`pece-native`) providing `NotificationListenerService` capture, 30-day SMS inbox backfill, Google Play Services UPI QR scanning, preferred UPI app launch (`PhonePe`, `GPay`, `Paytm`, `BHIM`), and haptic feedback.
- Local vendor memory (`vendor_tag` and alias matching across past and future alerts) plus one-tap vendor identification UI.
- 6-stage local multi-agent spending assistant (`Orchestrator`) with mandatory human-in-the-loop approval before database writes.
- Size-optimized signed ARM64 Android release APK build script (`scripts/build-android-apk.sh`, ~5.35 MB APK).
