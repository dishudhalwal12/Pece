# Kharch — Principal Systems, Performance & UX Audit

---

## 1. SYSTEM ARCHITECTURE & HOW THE APP ACTUALLY WORKS

### Runtime Architecture
The repository contains **three overlapping runtimes**:
1. **Flutter Android App (`kharch_mobile/`)**: Material 3 Flutter client (`lib/`) + native Android Kotlin service (`KharchNotificationListenerService`, `NotificationSyncWorker`, `MainActivity`) communicating over `MethodChannel("com.kharch.companion/bridge")`.
2. **Next.js 16 PWA (`src/`)**: React 19 + Next.js App Router frontend + Dexie (`IndexedDB`) offline cache (`src/utils/db.js`, `src/utils/syncQueue.js`) + Next.js API Routes (`src/app/api/**`) connecting to MongoDB via Mongoose (`src/lib/mongodb.js`).
3. **Legacy/Duplicate Express Backend (`backend/`)**: Standalone Express 4 server (`backend/server.js`) duplicating 10 models and 12 route modules against the same MongoDB database.

### Exact Data Flows
- **a) Authentication & Session Persistence:**
  - *PWA*: Google OAuth (`POST /api/auth/google`) sets an `HttpOnly` `token` cookie (JWT).
  - *Flutter*: `GoogleSignIn` obtains an ID token → `POST /api/auth/google` returns a JWT → stored in `FlutterSecureStorage` (`kharch_auth_token`) and mirrored to `SharedPreferences` (`kharch_auth_token`).
  - *Native Bridge*: On `ApiService.init()` and `setToken()`, Flutter calls `NativeBridge.saveServerConfig(effectiveToken, baseUrl)` which writes `auth_token` and `backend_url` into native `SharedPreferences("KharchNativePrefs")`. `ApiService` also fetches a long-lived `DeviceToken` from `POST /api/companion/token` (`kharch_device_token` in `FlutterSecureStorage`) and triggers `flushPendingNotifications()`.
- **b) Passive UPI/SMS Capture → Sync → Matching → Ledger:**
  - `KharchNotificationListenerService.onNotificationPosted(sbn)` filters out `FLAG_GROUP_SUMMARY` / `FLAG_ONGOING_EVENT`, checks `PAYMENT_ALLOWLIST` (24 apps) and `SMS_ALLOWLIST` (6 apps), extracts `CharSequence` + `NotificationCompat.MessagingStyle`, applies `IGNORE_PATTERN` and `AMOUNT_PATTERN`, and computes a SHA-256 `idempotencyKey`.
  - Event JSON is queued into `SharedPreferences("KharchPendingEvents")` (max 100, deduplicated) and `NotificationSyncWorker` (`WorkManager`, `NetworkType.CONNECTED`, exponential 30s backoff) batches `POST /api/notifications/sync`.
  - Backend (`src/app/api/notifications/sync/route.js`) upserts `NotificationEvent` by `idempotencyKey`, runs `parseNotification` fallback if needed, and sequentially runs `processNotificationEvent()` (`src/lib/matchingEngine.js`) against `PaymentAttempt`s within a ±5 minute window. High-confidence matches auto-create a `Transaction`; others stay `UNMATCHED` in Inbox.
- **c) Active QR Scan & Pay → UPI Intent → Return:**
  - Flutter (`add_pay_screen.dart` / `qr_pay_screen.dart`) scans a `upi://` QR via `mobile_scanner` (or accepts manual VPA), fires a **non-blocking** `POST /api/payment-attempts`, and launches `upi://pay?pa=...&pn=...&am=...&cu=INR&tr=$paymentAttemptId` via `url_launcher`.
  - **Gap**: On return from the UPI app, `launchUrl` does **not** return UPI payment status (success/failure/cancel). The app relies on the passive Notification Listener (or manual Inbox conversion) to resolve the `PaymentAttempt`.
- **d) Offline Writes, Caching, and Sync:**
  - *Next.js PWA*: Has Dexie `IndexedDB` (`KharchDB` v3) + `pendingSync` FIFO queue (`src/utils/syncQueue.js`).
  - *Flutter Mobile*: **No local SQLite/Room/Hive/Dexie transaction cache or offline mutation queue.** Only `cached_user` (`SharedPreferences`), `KharchPendingEvents` (native notification queue), and `FlutterSecureStorage` tokens exist. All Flutter UI writes (`addTransaction`, `setOpeningBalance`, `convert`, `dismiss`) are direct request/response `http` calls that fail offline.

### Gaps Between Intended Design & Actual Code
- **Dual-screen duplication in Flutter**: Both `add_pay_screen.dart` and `add_transaction_screen.dart` + `qr_pay_screen.dart` exist simultaneously.
- **Orphaned Mascots**: `mascot_chill.jpg` and `mascot_savings.jpg` are bundled in `pubspec.yaml` and `assets/` (~764 KB combined) but not rendered in any screen.
- **Dead `backend/` server**: `backend/` duplicates `src/app/api/` and `src/models/` but Flutter and Next.js both target `https://kharch2026.vercel.app` (Next.js).

---

## 2. COMPLETE INVENTORY (EXACT COUNTS & LISTS)

- **Screens / Pages (20 total: 10 Flutter + 10 Next.js):**
  - *Flutter (`kharch_mobile/lib/screens/` — 10)*: `dashboard_screen.dart`, `inbox_screen.dart`, `analytics_screen.dart`, `reconcile_screen.dart`, `add_pay_screen.dart`, `add_transaction_screen.dart`, `qr_pay_screen.dart`, `spaces_screen.dart`, `settings_screen.dart`, `login_screen.dart`.
  - *Next.js (`src/app/` — 10)*: `page.js`, `login/page.js`, `add/page.js`, `pay/page.js`, `inbox/page.js`, `analytics/page.js`, `reconcile/page.js`, `spaces/page.js`, `settings/page.js`, plus `error.js` / `not-found.js`.
- **Reusable UI Components / Widgets (11 total: 9 Flutter + 2 Web):**
  - *Flutter (`kharch_mobile/lib/widgets/` — 9)*: `arcade_badge.dart`, `arcade_button.dart`, `arcade_card.dart`, `cute_coin_loader.dart`, `google_logo.dart`, `kharch_logo.dart`, `mascot_badge.dart`, `neo_chart.dart` (plus `ArcadeTheme` in `lib/theme/arcade_theme.dart`).
  - *Next.js (`src/components/` — 2)*: `AppShell.js`, `QRScanner.js`.
- **State Management (2):**
  - *Flutter*: `AppState` (`ChangeNotifier` in `kharch_mobile/lib/providers/app_state.dart`).
  - *Next.js*: `AppContext` (`src/context/AppContext.js`).
- **Backend API Endpoints (26 Next.js routes in `src/app/api/` + 12 Express route files in `backend/routes/`):**
  - *Auth (3)*: `POST /api/auth/google`, `POST /api/auth/logout`, `GET /api/auth/me` (Cookie/Bearer JWT).
  - *Companion (2)*: `POST /api/companion/token` (Auth), `GET /api/companion/download` (Public).
  - *Consent (2)*: `GET/POST /api/consent`, `GET /api/consent/my-data` (Auth).
  - *Health (1)*: `GET /api/health` (Public).
  - *Inbox (4)*: `GET /api/inbox`, `POST /api/inbox/accept-match`, `POST /api/inbox/convert`, `POST /api/inbox/dismiss` (Auth).
  - *Notifications (3)*: `GET /api/notifications`, `POST /api/notifications/sync`, `POST /api/notifications/ios-shortcut` (Auth/DeviceToken).
  - *Merchant Mappings (1)*: `GET/POST /api/merchant-mappings` (Auth).
  - *Payment Attempts (2)*: `GET/POST /api/payment-attempts`, `GET/PATCH /api/payment-attempts/[id]` (Auth).
  - *Settings (2)*: `POST /api/settings/cleanup`, `DELETE /api/settings/delete-account` (Auth).
  - *Spaces (2)*: `GET/POST /api/spaces`, `PATCH/DELETE /api/spaces/[id]` (Auth).
  - *Summaries (4)*: `GET /api/summaries`, `GET /api/summaries/current`, `POST /api/summaries/opening`, `POST /api/summaries/closing` (Auth).
  - *Titles (2)*: `GET/POST /api/titles`, `GET /api/titles/recent` (Auth).
  - *Transactions (4)*: `GET/POST /api/transactions`, `GET/PATCH/DELETE /api/transactions/[id]`, `GET /api/transactions/dashboard`, `GET /api/transactions/analytics` (Auth).
- **Database Models / Schemas:**
  - *MongoDB (`src/models/` — 10)*: `User`, `Space`, `Transaction`, `ExpenseTitle`, `MonthlySummary`, `NotificationEvent`, `PaymentAttempt`, `MerchantMapping`, `Consent`, `DeviceToken`.
  - *Web Local (Dexie `KharchDB` v3 — 7 stores)*: `paymentAttempts`, `transactions`, `spaces`, `dashboardCache`, `notificationEvents`, `pendingSync`, `merchantMappings`.
  - *Mobile Local*: `FlutterSecureStorage` (`kharch_auth_token`, `kharch_device_token`), `SharedPreferences` (`cached_user`, `theme_mode`, `kharch_api_base_url`), `KharchNativePrefs`, `KharchPendingEvents`.
- **Native Android Components (`kharch_mobile/android/app/src/main/kotlin/com/kharch/kharch_mobile/`):**
  - `KharchNotificationListenerService` (`NotificationListenerService`)
  - `NotificationSyncWorker` (`WorkManager` `Worker`)
  - `MainActivity` (`MethodChannel("com.kharch.companion/bridge")` with 8 methods: `isNotificationListenerGranted`, `openNotificationSettings`, `openAppInfoSettings`, `isBatteryOptimizationIgnored`, `requestBatteryOptimization`, `saveServerConfig`, `flushPendingNotifications`, `getPipelineDebugStatus`).
- **Unused / Orphaned / Duplicate Files:**
  - `backend/` directory (entire Express server duplicates `src/app/api/` & `src/models/`).
  - `public/app-release.apk`, `public/KharchCompanion.apk`, `public/companion/app-release.apk` (3 duplicate ~6 MB APKs in `public/`).
  - `kharch_mobile/assets/mascot_chill.jpg` & `mascot_savings.jpg` (registered in `pubspec.yaml`, unused in screens).
  - `kharch_mobile/lib/screens/add_transaction_screen.dart` & `qr_pay_screen.dart` overlap heavily with `add_pay_screen.dart`.

---

## 3. UI PREFERENCES & DESIGN SYSTEM

- **Implemented Palette (`ArcadeTheme` in `kharch_mobile/lib/theme/arcade_theme.dart`)**:
  - `acidYellow` (`#D7F64A`), `punchPink` (`#E9509B`), `arcadeGreen` (`#39C98A`), `lightCanvas` (`#F8F3E8`), `lightSurface` (`#FFFBEF`), `pureBlack` (`#111111`), `lightBorderSubtle` (`#E7E2D7`).
  - Locked to **Light Mode** (`ThemeMode.light` in `main.dart`).
- **Typography, Borders & Cards**:
  - System `sans-serif` with `FontFeature.tabularFigures()` on scores.
  - `ArcadeCard` supports Level 1 quiet surfaces (`1px #E7E2D7`, no shadow) and Level 2 hero surfaces (`2px #111111`, `0 4px 0 #111111` offset shadow). `ArcadeButton` uses `90ms` press translation.
- **Navigation, Icons & Charts**:
  - Bottom nav (Home, Audit, center QR/Pay, Analytics, Spaces) + top-right Inbox & Settings icons. Uses `MaterialIcons` (tree-shaken to ~11.6 KB) and custom `NeoChart` (`neo_chart.dart`); Web uses `lucide-react` + `recharts`.
- **Consistency Rating: 5.5 / 10** — While `ArcadeTheme`, `ArcadeCard`, and `ArcadeButton` encode the Figma/Stitch tokens, individual screens (`dashboard_screen.dart`, `inbox_screen.dart`, `analytics_screen.dart`, `spaces_screen.dart`) still contain hardcoded `ArcadeTheme.pureBlack` borders, `punchPink` fills, and `w900` uppercase labels, creating visual heaviness and inconsistency between screens.

---

## 4. 70 MB APP SIZE & STORAGE BLOAT AUDIT

`kharch_mobile/build/app/outputs/flutter-apk/app-release.apk` is **69.3 MB** (`72.6M` bytes; `65.2 MB` when R8 was enabled). Exact root causes:
1. **No ABI Splitting / App Bundle (`build.gradle.kts`):**
   - `abiFilters += listOf("arm64-v8a", "armeabi-v7a")` bundles **two** complete native C++/Dart AOT engine binaries + plugin `.so` files into one fat APK instead of using `flutter build apk --split-per-abi` or `flutter build appbundle`.
2. **Minification & Resource Shrinking Disabled (`build.gradle.kts`):**
   - `isMinifyEnabled = false` and `isShrinkResources = false` leave unstripped Java/Kotlin bytecode and unused Android resources (~4 MB overhead).
3. **Heavy Dependencies (`pubspec.yaml`):**
   - `mobile_scanner: ^5.0.0` bundles Google ML Kit Barcode Scanning + CameraX native `.so` libraries across both ABIs (largest single plugin contributor).
   - `google_sign_in: ^6.2.1` + `flutter_secure_storage: ^9.0.0` (Tink/EncryptedSharedPreferences) + `androidx.work:work-runtime-ktx:2.9.0`.
4. **Uncompressed Asset & Repo Bloat:**
   - `kharch_mobile/assets/` contains **6 large JPEGs totaling ~2.23 MB** (`mascot_chill.jpg` 457 KB, `charm_vault.jpg` 423 KB, `charm_sunglasses_coin.jpg` 390 KB, `mascot_hero.jpg` 330 KB, `charm_coin_hero.jpg` 325 KB, `mascot_savings.jpg` 306 KB)—should be compressed WebP/PNGs under 50 KB each.
   - `public/` in the web repo contains **3 duplicate ~6 MB APKs (~18.3 MB total)** (`app-release.apk`, `KharchCompanion.apk`, `companion/app-release.apk`) inflating git/Vercel deployments.
5. **Runtime Storage Growth:**
   - `KharchPendingEvents` is capped at 100 events (good), but `NotificationEvent` in MongoDB stores full `rawText` indefinitely unless `/api/settings/cleanup` is manually called.

---

## 5. FUNCTIONAL ANALYSIS (ALL USER FLOWS)

| Flow | Est. Taps | Status | Exact Failure Points |
| :--- | :--- | :--- | :--- |
| 1. First-time Onboarding & Permissions | 6–10 | **Partially Broken** | Sideloaded APKs hit Android 13–15 *Restricted Settings* block; user must manually open App Info → `⋮` → Allow restricted settings, then Notification Access, then Battery Optimization. |
| 2. Login / Pairing | 2–3 | **Working** | Google Sign-In → `/api/auth/google` → `/api/companion/token` works; no email/password fallback in Flutter UI (`login_screen.dart` only has Google Sign-In). |
| 3. Automatic Expense Capture | 0 (Passive) | **Partially Broken** | Now queued via WorkManager + `MessagingStyle`, but relies on OEM not killing background processes and `COUNTERPARTY_PATTERN` regex (`3–30` chars) can truncate/miss merchant names. |
| 4. Scan QR & Pay | 4–5 | **Partially Broken** | `launchUrl('upi://pay...')` cannot receive payment success/cancel result on Android; `PaymentAttempt` stays `PENDING` if notification isn't captured. |
| 5. Inbox Review & Categorization | 3–4 | **Working** | Works via `/api/inbox/convert` & `/api/inbox/accept-match`, but exposes raw notification text and technical terms. |
| 6. Manual Expense Entry | 4–6 | **Working** | Works online, but **fails completely offline** in Flutter (no local mutation queue). |
| 7. Spaces / Multi-wallet | 3–4 | **Working** | Switching spaces works; requires manual refresh if network is slow. |
| 8. Analytics & Reconciliation | 3–5 | **Working** | Works when `openingBalance` is set; Audit screen requires manual bank closing balance entry. |

---

## 6. LOGICAL & TECHNICAL PRODUCTION-READINESS AUDIT

### Logic, Security & Scalability Findings
- **Hardcoded JWT Fallback (`src/lib/auth.js:41`):** `process.env.JWT_SECRET || 'fallback_secret_key'` allows token forgery if `JWT_SECRET` is ever unset in an environment.
- **Permissive CORS (`backend/server.js:69-70`):** Legacy Express server returns `callback(null, true)` for *all* origins with `credentials: true`.
- **`.env` Present in Repo (`backend/.env`):** Environment file exists on disk in `backend/.env`.
- **DB Write on Every Auth Request (`src/lib/auth.js:33-34`):** `DeviceToken` queries do `deviceRecord.lastUsedAt = new Date(); await deviceRecord.save();` on every single API call.
- **Sequential N+1 Matching (`src/app/api/notifications/sync/route.js:86-95`):** Loops over `savedEvents` sequentially, running multiple MongoDB queries per event.
- **Zero Real Test Coverage:** `kharch_mobile/test/widget_test.dart` is 897 bytes (default template); no unit/integration tests for `KharchNotificationListenerService`, `NotificationSyncWorker`, or API routes.
- **Debug Signing in Release (`build.gradle.kts:37`):** `signingConfig = signingConfigs.getByName("debug")`—cannot be published to Google Play Store.

### Top 10 P0/P1 Production Blockers
1. **P0:** Release APK is signed with the debug keystore (`signingConfigs.getByName("debug")`).
2. **P0:** Hardcoded `'fallback_secret_key'` in `src/lib/auth.js` if `JWT_SECRET` is missing.
3. **P0:** `backend/.env` exists inside `backend/` alongside duplicate Express code.
4. **P1:** Flutter has no offline transaction queue/cache (unlike Web Dexie); offline manual entries fail.
5. **P1:** Fat 69.3 MB APK due to dual-ABI bundling + unshrunk assets/ML Kit (`--split-per-abi` / `.aab` cuts it roughly in half).
6. **P1:** Sideloaded Android 13–15 *Restricted Settings* blocks Notification Listener for non-technical users.
7. **P1:** `DeviceToken` write-on-every-read in `src/lib/auth.js` creates unnecessary MongoDB write load.
8. **P1:** Sequential `for` loop in `/api/notifications/sync` creates N+1 DB latency on batch syncs.
9. **P1:** No Crashlytics/Sentry error reporting or structured telemetry in Flutter.
10. **P1:** Zero automated tests for parser regexes, WorkManager sync, or API endpoints.

---

## 7. BUSINESS & NON-TECHNICAL / NON-FINANCIAL UX AUDIT

- **Jargon Exposed to Everyday Users:**
  - `"Reconcile"`, `"Audit Discrepancy"`, `"Opening Balance"`, `"Calculated Ledger"`, `"Actual Bank Closing"`, `"Notification Listener"`, `"Battery Optimization"`, `"OEM task killers"`, `"UPI ID / VPA"`, `"Grant Access (Once Only)"`, `"Android 13+ blocked? Tap here → ⋮ → Allow restricted settings"`.
- **Highest-Friction Uninstall Moments (< 2 minutes):**
  1. Installing an APK and hitting Play Protect + Android 13+ *"Restricted setting"* grayed-out toggle.
  2. Opening Home and seeing a warning banner to *"Set Opening Balance"* before they've even logged a chai/coffee.
  3. Seeing `"Audit"` and `"Reconcile"` when they just want to know *"How much did I spend this week?"*.
- **Core Value vs. Bloat:**
  - *High-retention core*: Automatic UPI/SMS expense capture + 2-tap categorization + daily/monthly spend summary.
  - *Confusion/bloat*: Accounting-heavy month-end ledger reconciliation, duplicate Add/Pay flows, and manual Spaces setup.

---

## 8. EXECUTIVE SCORECARD

| Category | Score | 1-Line Justification |
| :--- | :---: | :--- |
| **Architecture & Code Quality** | **5 / 10** | Solid MongoDB/Next.js core, but diluted by a duplicate `backend/` Express server, duplicate Flutter Add/Pay screens, and no Flutter offline DB. |
| **Core Notification Pipeline Reliability** | **7 / 10** | WorkManager + persistent queue + `MessagingStyle` + `DeviceToken` fixes make capture resilient, though OEM battery killers and sideload restrictions remain hurdles. |
| **App Size & Storage Efficiency** | **3 / 10** | 69.3 MB fat universal APK with R8 disabled, 2.23 MB of unoptimized JPEG mascots, ML Kit bundled, and 18 MB of duplicate APKs in `public/`. |
| **Non-Technical User Experience** | **4 / 10** | Heavy accounting jargon ("Reconcile", "Ledger", "VPA", "Audit Discrepancy") and 3-step Android permission friction will lose non-tech users fast. |
| **Production Readiness** | **4 / 10** | Debug-signed release build, hardcoded JWT fallback, zero automated test coverage, and no crash telemetry block a real public launch. |
