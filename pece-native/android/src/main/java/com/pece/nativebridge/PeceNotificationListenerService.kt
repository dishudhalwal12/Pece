package com.pece.nativebridge

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

internal object PeceAlertBuffer {
    const val PREFS_NAME = "pece_native_prefs"
    private const val KEY_QUEUE = "pending_alerts_json"
    private const val KEY_RECENT_MSG_KEYS = "recent_msg_keys_json"
    const val KEY_SERVICE_CONNECTED = "service_connected"
    private const val MAX_ITEMS = 50
    private const val MAX_RECENT_KEYS = 200
    private val lock = Any()

    fun enqueueIfNew(context: Context, dedupeKey: String, item: JSONObject): Boolean {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val recentRaw = prefs.getString(KEY_RECENT_MSG_KEYS, "[]") ?: "[]"
            val recentArr = try {
                JSONArray(recentRaw)
            } catch (_: Exception) {
                JSONArray()
            }
            for (i in 0 until recentArr.length()) {
                if (recentArr.optString(i) == dedupeKey) {
                    return false
                }
            }
            recentArr.put(dedupeKey)
            val trimmedKeys = if (recentArr.length() > MAX_RECENT_KEYS) {
                val next = JSONArray()
                val start = recentArr.length() - MAX_RECENT_KEYS
                for (i in start until recentArr.length()) {
                    next.put(recentArr.get(i))
                }
                next
            } else {
                recentArr
            }

            val existingRaw = prefs.getString(KEY_QUEUE, "[]") ?: "[]"
            val arr = try {
                JSONArray(existingRaw)
            } catch (_: Exception) {
                JSONArray()
            }
            arr.put(item)
            val trimmed = if (arr.length() > MAX_ITEMS) {
                val next = JSONArray()
                val start = arr.length() - MAX_ITEMS
                for (i in start until arr.length()) {
                    next.put(arr.get(i))
                }
                next
            } else {
                arr
            }
            prefs.edit()
                .putString(KEY_QUEUE, trimmed.toString())
                .putString(KEY_RECENT_MSG_KEYS, trimmedKeys.toString())
                .commit()
            return true
        }
    }

    fun count(context: Context): Int {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val existingRaw = prefs.getString(KEY_QUEUE, "[]") ?: "[]"
            return try {
                JSONArray(existingRaw).length()
            } catch (_: Exception) {
                0
            }
        }
    }

    fun peek(context: Context): JSONArray {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val existingRaw = prefs.getString(KEY_QUEUE, "[]") ?: "[]"
            return try {
                JSONArray(existingRaw)
            } catch (_: Exception) {
                JSONArray()
            }
        }
    }

    fun ack(context: Context, ackIds: Set<String>): Int {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val existingRaw = prefs.getString(KEY_QUEUE, "[]") ?: "[]"
            val arr = try {
                JSONArray(existingRaw)
            } catch (_: Exception) {
                JSONArray()
            }
            val remaining = JSONArray()
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                val id = obj.optString("alertId", "")
                if (id.isEmpty() || !ackIds.contains(id)) {
                    remaining.put(obj)
                }
            }
            prefs.edit().putString(KEY_QUEUE, remaining.toString()).commit()
            return remaining.length()
        }
    }
}

class PeceNotificationListenerService : NotificationListenerService() {

    companion object {
        @Volatile
        internal var onNewAlertCallback: (() -> Unit)? = null

        // Exact 24 payment, UPI & banking app packages
        private val PAYMENT_ALLOWLIST = mapOf(
            "com.phonepe.app" to "PhonePe",
            "com.google.android.apps.nbu.paisa.user" to "GPay",
            "net.one97.paytm" to "Paytm",
            "in.org.npci.upiapp" to "BHIM",
            "com.dreamplug.androidapp" to "CRED",
            "com.sbi.upi" to "SBI Pay",
            "com.sbi.lotusintouch" to "YONO SBI",
            "com.csam.icici.bank.imobile" to "iMobile ICICI",
            "com.hdfcbank.android" to "HDFC Bank",
            "com.myairtelapp" to "Airtel Thanks",
            "com.jio.myjio" to "JioPay",
            "com.msf.kbank.mobile" to "Kotak Bank",
            "com.axis.mobile" to "Axis Mobile",
            "com.bankofbaroda.mconnect" to "bob World",
            "com.canarabank.mobility" to "Canara ai1",
            "com.indusind.mobile" to "IndusMobile",
            "in.co.yesbank" to "Yes Bank",
            "indwin.c3.shareapp" to "Slice",
            "money.jupiter" to "Jupiter",
            "com.epifi.paisa" to "Fi Money",
            "com.fampay.in" to "FamPay",
            "in.amazon.mShop.android.shopping" to "Amazon Pay",
            "com.whatsapp" to "WhatsApp Pay",
            "com.naviapp" to "Navi"
        )

        // Exact 6 SMS & messaging app packages
        private val SMS_ALLOWLIST = mapOf(
            "com.google.android.apps.messaging" to "Google Messages",
            "com.samsung.android.messaging" to "Samsung Messages",
            "com.android.mms" to "SMS",
            "com.truecaller" to "Truecaller",
            "com.microsoft.android.smsorganizer" to "SMS Organizer",
            "org.thoughtcrime.securesms" to "Signal"
        )

        private val AMOUNT_PATTERN = Regex(
            """(?:(?:rs\.?|inr|₹)[\s\u00A0]*([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?))|(?:([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?)[\s\u00A0]*(?:rs\.?|inr|₹))|(?:(?:debited|credited)\s+(?:by|with|for)\s+([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?))""",
            RegexOption.IGNORE_CASE
        )

        private val BANK_KEYWORD_PATTERN = Regex(
            """(?:debited|credited|a/c|acct|account|upi|utr|bank|vpa|imps|neft|rtgs|spent|paid|withdrawn|deposited|refunded|txn|transaction|mandate|sip|avl\s*bal|available\s*bal)""",
            RegexOption.IGNORE_CASE
        )

        private val BANK_SMS_STRONG_CUE_PATTERN = Regex(
            """(?:a/c|\bac\b|acct|\bx+\d{3,6}\b|upi|utr|neft|imps|rtgs|avl\s*bal|available\s*bal|debited|credited|withdrawn|sent\s+(?:rs|inr|₹)|spent\s+(?:rs|inr|₹)|paid\s+(?:rs|inr|₹|to)|mandate|umn\s*:)""",
            RegexOption.IGNORE_CASE
        )

        private val MANDATE_LIFECYCLE_CUE_PATTERN = Regex(
            """(?:upi[\s-]*mandate|\be-?mandate\b|\bautopay\b|\bumn\s*:|\bmandate\b).*(?:will\s+be\s+debited|created|modified|revoked|cancelled|canceled|paused|debited|executed|pre-?debit)""",
            RegexOption.IGNORE_CASE
        )

        private val GENUINE_CASHBACK_CREDIT_PATTERN = Regex(
            """\bcashback\b.*\b(?:credited|deposited|received)\b|\b(?:credited|deposited)\b.*\bcashback\b""",
            RegexOption.IGNORE_CASE
        )

        private val URL_SPAM_PATTERN = Regex(
            """(?:https?://|bit\.ly/|tinyurl\.com/|wa\.me/|\bclick\s+here\b|\btap\s+here\b|\bdownload\s+app\b)""",
            RegexOption.IGNORE_CASE
        )

        private val IGNORE_PATTERN = Regex(
            """\b(otp|one[\s-]*time[\s-]*password|verification[\s-]*code|do[\s-]+not[\s-]+share|mpin|cvv|has\s+requested|requesting|collect\s+request|pre[\s-]*approved|loan|apply\s+now|grab|claim\s+now|credit\s+limit|disbursal|instant\s+cash|wallet\s+bonus|offer|win|reward|congratulations|kyc\s+update|verify\s+now|declined|failed|unsuccessful|insufficient)\b""",
            RegexOption.IGNORE_CASE
        )

        private val NON_MANDATE_DUE_PATTERN = Regex(
            """\b(due\s+on|due\s+reminder|reminder)\b""",
            RegexOption.IGNORE_CASE
        )

        private val PURE_BALANCE_PATTERN = Regex(
            """\b(available\s+balance|avail\s+bal|e-statement)\b""",
            RegexOption.IGNORE_CASE
        )

        private val ACTION_VERB_PATTERN = Regex(
            """\b(debited|credited|spent|paid|withdrawn|deposited|refunded)\b""",
            RegexOption.IGNORE_CASE
        )

        private val PERSONAL_PHONE_SENDER_PATTERN = Regex("""^\+?\d{5,15}$""")
        private val DLT_HEADER_STRIP_PREFIX = Regex("""^[A-Z]{2}-""", RegexOption.IGNORE_CASE)
        private val DLT_HEADER_STRIP_SUFFIX = Regex("""-(T|S|G|P)$""", RegexOption.IGNORE_CASE)

        internal fun normalizeDltSender(sender: String): String {
            var s = sender.trim().uppercase(Locale.US)
            if (s.isEmpty()) return s
            s = DLT_HEADER_STRIP_PREFIX.replace(s, "")
            s = DLT_HEADER_STRIP_SUFFIX.replace(s, "")
            return s.trim()
        }

        internal fun isPromotionalDltSender(sender: String): Boolean {
            val clean = sender.trim()
            if (clean.isEmpty()) return false
            if (PERSONAL_PHONE_SENDER_PATTERN.matches(clean)) return true
            return clean.uppercase(Locale.US).endsWith("-P")
        }

        internal fun hasSpamOrNoise(combined: String): Boolean {
            if (URL_SPAM_PATTERN.containsMatchIn(combined) || IGNORE_PATTERN.containsMatchIn(combined)) {
                return true
            }
            val isMandateLifecycle = MANDATE_LIFECYCLE_CUE_PATTERN.containsMatchIn(combined)
            if (!isMandateLifecycle && NON_MANDATE_DUE_PATTERN.containsMatchIn(combined)) {
                return true
            }
            if (!isMandateLifecycle && Regex("""\bcashback\b""", RegexOption.IGNORE_CASE).containsMatchIn(combined)
                && !GENUINE_CASHBACK_CREDIT_PATTERN.containsMatchIn(combined)
            ) {
                return true
            }
            if (!isMandateLifecycle
                && PURE_BALANCE_PATTERN.containsMatchIn(combined)
                && !ACTION_VERB_PATTERN.containsMatchIn(combined)
            ) {
                return true
            }
            return false
        }

        internal fun isAuthenticTransactionAlert(combined: String, requireBankCue: Boolean): Boolean {
            if (hasSpamOrNoise(combined)) return false
            if (MANDATE_LIFECYCLE_CUE_PATTERN.containsMatchIn(combined)) {
                return AMOUNT_PATTERN.containsMatchIn(combined) || Regex("""\bumn\s*:""", RegexOption.IGNORE_CASE).containsMatchIn(combined)
            }
            if (!AMOUNT_PATTERN.containsMatchIn(combined)) return false
            if (requireBankCue && !BANK_KEYWORD_PATTERN.containsMatchIn(combined)) return false
            return true
        }

        internal fun isAuthenticBankSmsInboxMessage(sender: String, body: String): Boolean {
            val cleanSender = sender.trim()
            val cleanBody = body.trim()
            if (cleanBody.isEmpty()) return false
            // Reject personal 10-digit/international phone numbers, numeric promo shortcodes, and DLT -P promo headers
            if (isPromotionalDltSender(cleanSender)) return false
            val normalizedSender = normalizeDltSender(cleanSender)
            val combined = if (normalizedSender.isNotEmpty()) "$normalizedSender · $cleanBody" else cleanBody
            if (hasSpamOrNoise(combined)) return false
            if (MANDATE_LIFECYCLE_CUE_PATTERN.containsMatchIn(cleanBody)) {
                return AMOUNT_PATTERN.containsMatchIn(cleanBody) || Regex("""\bumn\s*:""", RegexOption.IGNORE_CASE).containsMatchIn(cleanBody)
            }
            if (!AMOUNT_PATTERN.containsMatchIn(cleanBody)) return false
            return BANK_SMS_STRONG_CUE_PATTERN.containsMatchIn(cleanBody)
        }

        internal fun formatIstIso(epochMs: Long): String {
            val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'+05:30'", Locale.US)
            sdf.timeZone = TimeZone.getTimeZone("Asia/Kolkata")
            return sdf.format(Date(epochMs))
        }

        internal fun sha256Short(input: String): String {
            val bytes = MessageDigest.getInstance("SHA-256").digest(input.toByteArray())
            return bytes.take(12).joinToString("") { "%02x".format(it) }
        }
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        val prefs = getSharedPreferences(PeceAlertBuffer.PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putBoolean(PeceAlertBuffer.KEY_SERVICE_CONNECTED, true).apply()
        onNewAlertCallback?.invoke()
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        val prefs = getSharedPreferences(PeceAlertBuffer.PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putBoolean(PeceAlertBuffer.KEY_SERVICE_CONNECTED, false).apply()
        try {
            requestRebind(ComponentName(this, PeceNotificationListenerService::class.java))
        } catch (_: Exception) {
        }
    }

    private fun tryEnqueueCandidate(
        pkg: String,
        sourceApp: String,
        isSmsApp: Boolean,
        title: String,
        body: String,
        msgTimeMs: Long
    ): Boolean {
        val rawTitle = title.trim()
        val cleanTitle = if (isSmsApp) {
            if (isPromotionalDltSender(rawTitle)) return false
            normalizeDltSender(rawTitle)
        } else {
            rawTitle
        }
        val cleanBody = body.trim()
        val combined = listOf(cleanTitle, cleanBody)
            .filter { it.isNotEmpty() }
            .distinct()
            .joinToString(" · ")
        if (combined.isEmpty()) return false

        // Strict local 3-layer privacy & anti-loan/spam guard before storage
        if (!isAuthenticTransactionAlert(combined, isSmsApp)) return false

        val dedupeKey = sha256Short("$pkg|${msgTimeMs / 60000L}|$cleanTitle|$cleanBody")
        val payload = JSONObject()
            .put("alertId", dedupeKey)
            .put("title", cleanTitle)
            .put("body", cleanBody)
            .put("rawText", combined)
            .put("sourceApp", sourceApp)
            .put("packageName", pkg)
            .put("timestamp", formatIstIso(msgTimeMs))

        return PeceAlertBuffer.enqueueIfNew(applicationContext, dedupeKey, payload)
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        val item = sbn ?: return
        val notification = item.notification ?: return

        val flags = notification.flags
        if ((flags and Notification.FLAG_GROUP_SUMMARY) != 0) return
        if ((flags and Notification.FLAG_ONGOING_EVENT) != 0) return

        val pkg = item.packageName ?: return
        val lowerPkg = pkg.lowercase(Locale.US)
        val paymentLabel = PAYMENT_ALLOWLIST[lowerPkg]
        val smsLabel = SMS_ALLOWLIST[lowerPkg]
        if (paymentLabel == null && smsLabel == null) return
        val sourceApp = paymentLabel ?: smsLabel ?: "Bank SMS"
        val isSmsApp = smsLabel != null && paymentLabel == null

        val extras = notification.extras ?: return
        val extraTitle = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val text = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        val bigText = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.trim().orEmpty()
        val subText = extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString()?.trim().orEmpty()
        val textLines = extras.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)
            ?.mapNotNull { it?.toString()?.trim() }
            ?.filter { it.isNotEmpty() }
            ?: emptyList()

        var anyQueued = false

        // 1. MessagingStyle (e.g. PhonePe chat-style incoming alerts "sent ₹1 to you." + "sent ₹5 to you.")
        val messagingStyle = NotificationCompat.MessagingStyle
            .extractMessagingStyleFromNotification(notification)
        if (messagingStyle != null && messagingStyle.messages.isNotEmpty()) {
            for (msg in messagingStyle.messages) {
                val sender = msg.person?.name?.toString()?.trim()?.takeIf { it.isNotEmpty() }
                    ?: extraTitle
                val msgBody = msg.text?.toString()?.trim().orEmpty()
                val msgTs = if (msg.timestamp > 0L) msg.timestamp else item.postTime
                if (tryEnqueueCandidate(pkg, sourceApp, isSmsApp, sender, msgBody, msgTs)) {
                    anyQueued = true
                }
            }
            if (anyQueued) {
                onNewAlertCallback?.invoke()
            }
            return
        }

        // 2. InboxStyle multi-line text lines if each line carries its own ₹ transaction
        val lineMatches = textLines.filter { AMOUNT_PATTERN.containsMatchIn(it) }
        if (lineMatches.size > 1) {
            for ((idx, line) in lineMatches.withIndex()) {
                if (tryEnqueueCandidate(pkg, sourceApp, isSmsApp, extraTitle, line, item.postTime + idx)) {
                    anyQueued = true
                }
            }
            if (anyQueued) {
                onNewAlertCallback?.invoke()
                return
            }
        }

        // 3. Single flat notification body
        val primaryBody = when {
            bigText.length >= text.length && bigText.isNotEmpty() -> bigText
            textLines.isNotEmpty() -> textLines.joinToString(" ")
            else -> text
        }
        val bodyWithSub = listOf(primaryBody, subText)
            .filter { it.isNotEmpty() && !it.equals(extraTitle, ignoreCase = true) }
            .distinct()
            .joinToString(" · ")

        if (tryEnqueueCandidate(pkg, sourceApp, isSmsApp, extraTitle, bodyWithSub, item.postTime)) {
            onNewAlertCallback?.invoke()
        }
    }
}
