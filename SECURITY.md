# Security & Privacy Policy

## Data Storage & Processing

- Pece stores all transactions, budgets, reminders, merchant rules, and payment attempts in a local SQLite database (`pece.db`) inside the app private sandbox.
- Pece never asks for net-banking passwords, UPI PINs, OTPs, CVVs, or Account Aggregator logins.
- Android `NotificationListenerService` and SMS inbox sync filter out OTP messages, promotional DLT `-P` senders, phishing links, collect requests, and loan offers before saving anything to SQLite.
- Raw SMS bodies are scrubbed in memory after extraction so only merchant labels, amounts, account tails, and UPI reference IDs (UTRs) persist.

## Optional Cloud AI Calls

- The spending assistant runs locally by default.
- If you supply a Gemini API key in Settings, only anonymized spending summaries and redacted category metrics are sent to `generativelanguage.googleapis.com`.

## Reporting a Vulnerability

If you find a security or privacy issue, please open a report on [GitHub Issues](https://github.com/dishudhalwal12/Pece/issues) (without posting sensitive personal SMS logs) or contact the maintainer via GitHub `@dishudhalwal12`.

Please avoid including private transaction references, full VPAs, phone numbers, or API keys in public issue reports.
