# Kharch Privacy Policy

- **On-Device Filtering:** `KharchNotificationListenerService` filters notifications locally on your Android device. OTPs, verification codes, personal chats, and non-financial notifications are discarded before any network call.
- **Data Minimization:** `NotificationEvent.rawText` automatically expires in MongoDB after 7 days (`rawTextExpiresAt` TTL index).
- **Zero Ads / Zero Data Selling:** Kharch does not sell user data or embed third-party ad SDKs.
- **BYOK AI Audits:** When using the AI Monthly Audit, only anonymized monthly totals and category summaries are sent to Gemini using your own API key—never raw SMS text or account numbers.
- **Full Control:** You can revoke Notification Access or delete your account and data anytime from Settings.
