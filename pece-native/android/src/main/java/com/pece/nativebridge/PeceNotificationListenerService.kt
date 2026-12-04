package com.pece.nativebridge

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID

internal object PeceAlertBuffer {
    const val PREFS_NAME = "pece_native_prefs"
    private const val KEY_QUEUE = "pending_alerts_json"
    const val KEY_SERVICE_CONNECTED = "service_connected"
    private const val MAX_ITEMS = 50
    private val lock = Any()

    fun enqueue(context: Context, item: JSONObject) {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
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
            prefs.edit().putString(KEY_QUEUE, trimmed.toString()).commit()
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

        // Exact 24 payment, UPI & banking app packages from Kharch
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

        // Exact 6 SMS & messaging app packages from Kharch
        private val SMS_ALLOWLIST = mapOf(
            "com.google.android.apps.messaging" to "Google Messages",
            "com.samsung.android.messaging" to "Samsung Messages",
            "com.android.mms" to "SMS",
            "com.truecaller" to "Truecaller",
            "com.microsoft.android.smsorganizer" to "SMS Organizer",
            "org.thoughtcrime.securesms" to "Signal"
        )

        private val AMOUNT_PATTERN = Regex(
            """(?:(?:rs\.?|inr|₹)[\s\u00A0]*([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?))|(?:([0-9]+(?:,[0-9]+)*(?:\.[0-9]{1,2})?)[\s\u00A0]*(?:rs\.?|inr|₹))""",
            RegexOption.IGNORE_CASE
        )

        private val BANK_KEYWORD_PATTERN = Regex(
            """(?:debited|credited|a/c|acct|account|upi|bank|vpa|imps|neft|rtgs|spent|paid|withdrawn|deposited|refunded|txn|transaction|mandate|sip)""",
            RegexOption.IGNORE_CASE
        )

        private val IGNORE_PATTERN = Regex(
            """\b(otp|one[\s-]*time[\s-]*password|verification[\s-]*code|do[\s-]+not[\s-]+share|mpin|cvv|has\s+requested|requesting|collect\s+request|cashback|offer|win|reward|declined|failed|unsuccessful|insufficient|available\s+balance|avail\s+bal|e-statement|due\s+on|reminder)\b""",
            RegexOption.IGNORE_CASE
        )

        private fun formatIstIso(epochMs: Long): String {
            val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'+05:30'", Locale.US)
            sdf.timeZone = TimeZone.getTimeZone("Asia/Kolkata")
            return sdf.format(Date(epochMs))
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

        val extras = notification.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val text = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        val bigText = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.trim().orEmpty()
        val subText = extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString()?.trim().orEmpty()
        val textLines = extras.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)
            ?.mapNotNull { it?.toString()?.trim() }
            ?.filter { it.isNotEmpty() }
            ?: emptyList()
        val messagingStyle = NotificationCompat.MessagingStyle
            .extractMessagingStyleFromNotification(notification)
        val msgBody = messagingStyle?.messages?.lastOrNull()?.text?.toString()?.trim().orEmpty()

        val body = when {
            msgBody.isNotEmpty() -> msgBody
            bigText.length >= text.length && bigText.isNotEmpty() -> bigText
            textLines.isNotEmpty() -> textLines.joinToString(" ")
            else -> text
        }

        val combined = listOf(title, body, subText)
            .filter { it.isNotEmpty() }
            .distinct()
            .joinToString(" · ")
        if (combined.isEmpty()) return

        // Strict local privacy guard before storage
        if (IGNORE_PATTERN.containsMatchIn(combined)) return
        if (!AMOUNT_PATTERN.containsMatchIn(combined)) return
        if (smsLabel != null && !BANK_KEYWORD_PATTERN.containsMatchIn(combined)) return

        val sourceApp = paymentLabel ?: smsLabel ?: "Bank SMS"
        val payload = JSONObject()
            .put("alertId", UUID.randomUUID().toString())
            .put("rawText", combined)
            .put("sourceApp", sourceApp)
            .put("packageName", pkg)
            .put("timestamp", formatIstIso(item.postTime))

        PeceAlertBuffer.enqueue(applicationContext, payload)
        onNewAlertCallback?.invoke()
    }
}
