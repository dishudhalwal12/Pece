package com.kharch.kharch_mobile

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.security.MessageDigest

class KharchNotificationListenerService : NotificationListenerService() {

    companion object {
        private const val TAG = "KharchNotifService"
        const val PREFS_NAME = "KharchNativePrefs"
        const val KEY_AUTH_TOKEN = "auth_token"
        const val KEY_BACKEND_URL = "backend_url"
        const val KEY_AUTO_SYNC_ENABLED = "auto_sync_enabled"

        // Debug diagnostic keys
        const val KEY_SERVICE_CONNECTED = "service_connected"
        const val KEY_SERVICE_CONNECTED_AT = "service_connected_at"
        const val KEY_LAST_NOTIFICATION_SEEN_AT = "last_notification_seen_at"
        const val KEY_LAST_CAPTURED_PACKAGE = "last_captured_package"
        const val KEY_LAST_SYNC_STATUS = "last_sync_status"
        const val KEY_LAST_SYNC_TIMESTAMP = "last_sync_timestamp"
        const val KEY_PENDING_QUEUE_COUNT = "pending_queue_count"

        // Allowlisted UPI, banking & payment bank applications
        private val PAYMENT_ALLOWLIST = setOf(
            "com.phonepe.app",
            "com.google.android.apps.nbu.paisa.user",
            "net.one97.paytm",
            "in.org.npci.upiapp",
            "com.dreamplug.androidapp",
            "com.sbi.upi",
            "com.sbi.lotusintouch",
            "com.csam.icici.bank.imobile",
            "com.hdfcbank.android",
            "com.myairtelapp",
            "com.jio.myjio",
            "com.msf.kbank.mobile",
            "com.axis.mobile",
            "com.bankofbaroda.mconnect",
            "com.canarabank.mobility",
            "com.indusind.mobile",
            "in.co.yesbank",
            "indwin.c3.shareapp",
            "money.jupiter",
            "com.epifi.paisa",
            "com.fampay.in",
            "in.amazon.mShop.android.shopping",
            "com.whatsapp",
            "com.naviapp"
        )

        // Allowlisted SMS & messaging applications (require banking keyword + amount)
        private val SMS_ALLOWLIST = setOf(
            "com.google.android.apps.messaging",
            "com.samsung.android.messaging",
            "com.android.mms",
            "com.truecaller",
            "com.microsoft.android.smsorganizer",
            "org.thoughtcrime.securesms"
        )

        private val AMOUNT_PATTERN = Regex(
            """(?:(?:rs\.?|inr|₹)[\s\u00A0]*([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?))|(?:([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?)[\s\u00A0]*(?:rs\.?|inr|₹))""",
            RegexOption.IGNORE_CASE
        )
        private val BANK_KEYWORD_PATTERN = Regex(
            """(?:debited|credited|a/c|acct|account|upi|bank|vpa|imps|neft|rtgs|spent|paid|withdrawn|deposited|refunded|txn|transaction)""",
            RegexOption.IGNORE_CASE
        )
        private val IGNORE_PATTERN = Regex(
            """\b(otp|one time password|verification code|has requested|requesting|collect request|cashback|offer|win|reward|declined|failed|unsuccessful|insufficient|available balance|avail bal|e-statement|due on|reminder)\b""",
            RegexOption.IGNORE_CASE
        )
        private val DEBIT_PATTERN = Regex(
            """(?:paid|debited|sent|spent|transferred to|withdrawn|dr\.?|vpa)""",
            RegexOption.IGNORE_CASE
        )
        private val CREDIT_PATTERN = Regex(
            """(?:received|credited|refunded|deposited|cr\.?)""",
            RegexOption.IGNORE_CASE
        )
        private val COUNTERPARTY_PATTERN = Regex(
            """(?:to|from|at)\s+([A-Za-z0-9\s&.-]{3,30})""",
            RegexOption.IGNORE_CASE
        )
        private val INVESTMENT_PATTERN = Regex(
            """(?:iccl|indian clearing corp|bse star|nse clearing|zerodha|coin by zerodha|groww|kuvera|indmoney|paytm money|upstox|angel one|mfcentral|cams|kfintech|\bsip\b|mutual fund|\bnps\b|\bppf\b)""",
            RegexOption.IGNORE_CASE
        )
        private val SELF_TRANSFER_PATTERN = Regex(
            """(?:self transfer|own account)""",
            RegexOption.IGNORE_CASE
        )
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit()
            .putBoolean(KEY_SERVICE_CONNECTED, true)
            .putLong(KEY_SERVICE_CONNECTED_AT, System.currentTimeMillis())
            .apply()
        Log.d(TAG, "NotificationListenerService connected")
        NotificationSyncWorker.enqueueFlush(applicationContext)
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit()
            .putBoolean(KEY_SERVICE_CONNECTED, false)
            .apply()
        Log.w(TAG, "NotificationListenerService disconnected; requesting rebind")
        try {
            requestRebind(ComponentName(this, KharchNotificationListenerService::class.java))
        } catch (e: Exception) {
            Log.e(TAG, "Failed to requestRebind: ${e.message}")
        }
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return

        val flags = sbn.notification.flags
        if ((flags and Notification.FLAG_GROUP_SUMMARY) != 0) return
        if ((flags and Notification.FLAG_ONGOING_EVENT) != 0) return

        val pkgName = sbn.packageName
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val isEnabled = prefs.getBoolean(KEY_AUTO_SYNC_ENABLED, true)
        if (!isEnabled) return

        val isPaymentApp = PAYMENT_ALLOWLIST.contains(pkgName)
        val isSmsApp = SMS_ALLOWLIST.contains(pkgName)
        if (!isPaymentApp && !isSmsApp) return

        prefs.edit()
            .putLong(KEY_LAST_NOTIFICATION_SEEN_AT, System.currentTimeMillis())
            .putString(KEY_LAST_CAPTURED_PACKAGE, pkgName)
            .apply()

        val extras = sbn.notification.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString() ?: ""
        val text = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString() ?: ""
        val bigText = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString() ?: ""
        val subText = extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString() ?: ""
        val textLines = extras.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)
            ?.mapNotNull { it?.toString()?.trim() }
            ?.filter { it.isNotEmpty() }
            ?: emptyList()

        val messagingStyle = NotificationCompat.MessagingStyle
            .extractMessagingStyleFromNotification(sbn.notification)
        val latestMessageText = messagingStyle?.messages?.lastOrNull()?.text?.toString() ?: ""

        val parts = ArrayList<String>()
        if (title.isNotBlank()) parts.add(title.trim())
        val primaryBody = bigText.ifEmpty { text }.trim()
        if (primaryBody.isNotBlank()) parts.add(primaryBody)
        if (latestMessageText.isNotBlank()) parts.add(latestMessageText.trim())
        if (subText.isNotBlank()) parts.add(subText.trim())
        parts.addAll(textLines)

        val combined = parts.distinct().joinToString(" ").trim()
        if (combined.isEmpty()) return

        // Early negative-keyword filter (OTP, requests, promos, balance alerts, failures)
        if (IGNORE_PATTERN.containsMatchIn(combined)) {
            Log.d(TAG, "Ignored non-transaction notification from $pkgName")
            return
        }

        if (isSmsApp && !BANK_KEYWORD_PATTERN.containsMatchIn(combined)) {
            return // Ignore regular non-financial SMS/chat messages
        }

        val amtMatch = AMOUNT_PATTERN.find(combined) ?: return
        val rawAmountStr = (amtMatch.groups[1]?.value ?: amtMatch.groups[2]?.value)
            ?.replace(",", "")
            ?: return
        val amount = rawAmountStr.toDoubleOrNull() ?: return

        var type = "DEBIT"
        if (CREDIT_PATTERN.containsMatchIn(combined) && !DEBIT_PATTERN.containsMatchIn(combined)) {
            type = "CREDIT"
        }

        val txnKind = when {
            INVESTMENT_PATTERN.containsMatchIn(combined) -> "INVESTMENT"
            SELF_TRANSFER_PATTERN.containsMatchIn(combined) -> "SELF_TRANSFER"
            type == "CREDIT" -> "INCOME"
            else -> "EXPENSE"
        }

        var counterparty = "Unknown Counterparty"
        val cpMatch = COUNTERPARTY_PATTERN.find(combined)
        if (cpMatch != null) {
            counterparty = cpMatch.groups[1]?.value?.trim() ?: counterparty
        }

        val postTime = sbn.postTime
        val roundedMinute = postTime / 60000
        val rawKey = "${roundedMinute}_${amount}_${pkgName}_$combined"
        val idempotencyKey = hashSha256(rawKey)

        Log.d(TAG, "Captured payment notification: $amount ($type) from $pkgName, key: $idempotencyKey")

        val item = JSONObject().apply {
            put("amount", amount)
            put("type", type)
            put("txnKind", txnKind)
            put("counterparty", counterparty)
            put("timestamp", postTime)
            put("sourceApp", pkgName)
            put("rawText", combined)
            put("idempotencyKey", idempotencyKey)
            put("parseStatus", "parsed")
        }

        // Persist into local queue first & enqueue WorkManager sync
        NotificationSyncWorker.enqueueEvent(applicationContext, item)
    }

    private fun hashSha256(input: String): String {
        val bytes = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.UTF_8))
        return bytes.joinToString("") { "%02x".format(it) }
    }
}
