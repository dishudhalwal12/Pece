# Contributing to Kharch

1. **Android / Flutter (`kharch_mobile/`):**
   - Run `flutter pub get`, `flutter analyze`, and `flutter test` before opening a PR.
   - Build split release APKs with `flutter build apk --release --split-per-abi`.
2. **Serverless API (`src/app/api/`):**
   - Copy `.env.example` to `.env.local` and configure `MONGODB_URI`, `JWT_SECRET`, and `GOOGLE_CLIENT_ID`.
   - Run `node --test src/lib/parsers/__tests__/notificationParser.test.js` to verify parser fixtures.
