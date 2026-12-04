package com.pece.nativebridge

import android.app.Notification
import android.content.Context
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

internal object PeceAlertBuffer {
    private const val PREFS_NAME = "pece_native_prefs"
    private const val KEY_QUEUE = "pending_alerts_json"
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
            prefs.edit().putString(KEY_QUEUE, trimmed.toString()).apply()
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

    fun drain(context: Context): JSONArray {
        synchronized(lock) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val existingRaw = prefs.getString(KEY_QUEUE, "[]") ?: "[]"
            prefs.edit().putString(KEY_QUEUE, "[]").apply()
            return try {
                JSONArray(existingRaw)
            } catch (_: Exception) {
                JSONArray()
            }
        }
    }
}

class PeceNotificationListenerService : NotificationListenerService() {

    companion object {
        @Volatile
        internal var onNewAlertCallback: (() -> Unit)? = null

        private val OTP_REGEX = Regex(
            """\b(otp|one[\s-]*time[\s-]*password|verification[\s-]*code|do[\s-]+not[\s-]+share|mpin|cvv)\b""",
            RegexOption.IGNORE_CASE
        )

        private val PAYMENT_SIGNAL_REGEX = Regex(
            """(₹|rs\.?|inr|paid|debited|credited|sent|received|upi|vpa|mandate|sip|ref\b|\w+@[a-z0-9]+)""",
            RegexOption.IGNORE_CASE
        )

        private fun classifySourceApp(pkg: String): String? {
            val lower = pkg.lowercase(Locale.US)
            return when {
                lower == "com.google.android.apps.nbu.paisa.user" -> "GPay"
                lower == "com.phonepe.app" -> "PhonePe"
                lower == "net.one97.paytm" -> "Paytm"
                lower == "in.org.npci.upiapp" -> "BHIM"
                lower == "in.amazon.mshop.android.shopping" -> "Amazon Pay"
                lower == "com.dreamplug.androidapp" -> "CRED"
                lower.contains("messaging") || lower.contains(".mms") || lower.contains("sms") -> "Bank SMS"
                lower.contains("hdfc") -> "HDFC Bank"
                lower.contains("icici") -> "ICICI Bank"
                lower.contains("sbi") -> "SBI"
                lower.contains("axis") -> "Axis Bank"
                lower.contains("kotak") -> "Kotak Bank"
                lower.contains("idfc") -> "IDFC Bank"
                lower.contains("bank") -> "Bank App"
                else -> null
            }
        }

        private fun formatIstIso(epochMs: Long): String {
            val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'+05:30'", Locale.US)
            sdf.timeZone = TimeZone.getTimeZone("Asia/Kolkata")
            return sdf.format(Date(epochMs))
        }
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        val item = sbn ?: return
        val notification = item.notification ?: return

        // Ignore grouped summary notifications to avoid duplicate processing.
        if ((notification.flags and Notification.FLAG_GROUP_SUMMARY) != 0) {
            return
        }

        val pkg = item.packageName ?: return
        val sourceApp = classifySourceApp(pkg) ?: return

        val extras = notification.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val bigText = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.trim().orEmpty()
        val shortText = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        val body = if (bigText.length >= shortText.length) bigText else shortText
        val rawText = listOf(title, body).filter { it.isNotEmpty() }.distinct().joinToString(" · ")
        if (rawText.isEmpty()) {
            return
        }

        // Strict local privacy guard: discard OTP / CVV / MPIN messages immediately.
        if (OTP_REGEX.containsMatchIn(rawText)) {
            return
        }
        if (!PAYMENT_SIGNAL_REGEX.containsMatchIn(rawText)) {
            return
        }

        val payload = JSONObject()
            .put("rawText", rawText)
            .put("sourceApp", sourceApp)
            .put("packageName", pkg)
            .put("timestamp", formatIstIso(item.postTime))

        PeceAlertBuffer.enqueue(applicationContext, payload)
        onNewAlertCallback?.invoke()
    }
}
