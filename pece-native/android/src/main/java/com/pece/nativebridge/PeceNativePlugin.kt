package com.pece.nativebridge

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import android.provider.Telephony
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import org.json.JSONObject

@InvokeArg
internal class LaunchUpiArgs {
    lateinit var uri: String
    var preferredApp: String? = null
}

@InvokeArg
internal class AckAlertsArgs {
    var alertIds: List<String> = emptyList()
}

@InvokeArg
internal class SyncSmsArgs {
    var days: Int = 30
}

@InvokeArg
internal class TriggerHapticArgs {
    var style: String = "light"
}

@TauriPlugin
class PeceNativePlugin(private val activity: Activity) : Plugin(activity) {
    private var webViewRef: WebView? = null
    @Volatile
    private var lastUpiLaunchMs: Long = 0L

    override fun load(webView: WebView) {
        webViewRef = webView
        PeceNotificationListenerService.onNewAlertCallback = {
            dispatchWindowEvent("pece:alerts-queued", JSONObject())
        }
    }

    override fun onResume(activity: AppCompatActivity) {
        val elapsedMs = System.currentTimeMillis() - lastUpiLaunchMs
        val returnedFromUpi = lastUpiLaunchMs > 0L && elapsedMs in 0L..(15 * 60 * 1000L)
        if (returnedFromUpi) {
            lastUpiLaunchMs = 0L
        }
        val pendingCount = PeceAlertBuffer.count(activity)
        val detail = JSONObject()
            .put("returnedFromUpi", returnedFromUpi)
            .put("pendingAlertCount", pendingCount)
        dispatchWindowEvent("pece:app-resumed", detail)

        val pluginPayload = JSObject()
        pluginPayload.put("returnedFromUpi", returnedFromUpi)
        pluginPayload.put("pendingAlertCount", pendingCount)
        trigger("pece:app-resumed", pluginPayload)
    }

    private fun dispatchWindowEvent(name: String, detail: JSONObject) {
        val webView = webViewRef ?: return
        val script = "window.dispatchEvent(new CustomEvent('$name', { detail: $detail }));"
        webView.post {
            webView.evaluateJavascript(script, null)
        }
    }

    private fun isListenerEnabled(): Boolean {
        val enabledPackages = NotificationManagerCompat.getEnabledListenerPackages(activity)
        if (enabledPackages.contains(activity.packageName)) {
            return true
        }
        val flat = Settings.Secure.getString(
            activity.contentResolver,
            "enabled_notification_listeners"
        ) ?: return false
        val expected = ComponentName(activity, PeceNotificationListenerService::class.java)
            .flattenToString()
        return flat.split(':').any { it.trim().equals(expected, ignoreCase = true) }
    }

    private fun isBatteryUnrestricted(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            val pm = activity.getSystemService(Context.POWER_SERVICE) as PowerManager
            pm.isIgnoringBatteryOptimizations(activity.packageName)
        } else {
            true
        }
    }

    @Command
    fun scanUpiQr(invoke: Invoke) {
        val targetActivity = presentingActivity(invoke) ?: activity
        targetActivity.runOnUiThread {
            try {
                val options = GmsBarcodeScannerOptions.Builder()
                    .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                    .enableAutoZoom()
                    .build()
                val scanner = GmsBarcodeScanning.getClient(targetActivity, options)
                scanner.startScan()
                    .addOnSuccessListener { barcode ->
                        val res = JSObject()
                        res.put("rawValue", barcode.rawValue)
                        res.put("cancelled", false)
                        invoke.resolve(res)
                    }
                    .addOnCanceledListener {
                        val res = JSObject()
                        res.put("rawValue", null)
                        res.put("cancelled", true)
                        invoke.resolve(res)
                    }
                    .addOnFailureListener { exc ->
                        invoke.reject(exc.localizedMessage ?: "QR scanner unavailable on this device")
                    }
            } catch (exc: Exception) {
                invoke.reject(exc.localizedMessage ?: "Failed to launch QR scanner")
            }
        }
    }

    companion object {
        private const val REQ_READ_SMS = 4401

        private val PREFERRED_UPI_PACKAGES = mapOf(
            "phonepe" to "com.phonepe.app",
            "gpay" to "com.google.android.apps.nbu.paisa.user",
            "paytm" to "net.one97.paytm",
            "bhim" to "in.org.npci.upiapp"
        )
    }

    private fun resolvePreferredPackage(pm: PackageManager, preferredApp: String?): String? {
        val key = preferredApp?.trim()?.lowercase().orEmpty()
        val pkg = PREFERRED_UPI_PACKAGES[key] ?: return null
        return if (pm.getLaunchIntentForPackage(pkg) != null) pkg else null
    }

    @Command
    fun launchUpiIntent(invoke: Invoke) {
        val args = invoke.parseArgs(LaunchUpiArgs::class.java)
        val targetActivity = presentingActivity(invoke) ?: activity
        val parsedUri = Uri.parse(args.uri)
        val viewIntent = Intent(Intent.ACTION_VIEW, parsedUri)
        val pm = targetActivity.packageManager
        val preferredPkg = resolvePreferredPackage(pm, args.preferredApp)

        val directPkg = preferredPkg?.takeIf { pkg ->
            Intent(Intent.ACTION_VIEW, parsedUri).apply { setPackage(pkg) }.resolveActivity(pm) != null
        }

        if (directPkg == null) {
            val handlers = pm.queryIntentActivities(viewIntent, PackageManager.MATCH_DEFAULT_ONLY)
            if (handlers.isEmpty() && viewIntent.resolveActivity(pm) == null) {
                val res = JSObject()
                res.put("launched", false)
                res.put("mode", "no_upi_app")
                res.put("error", "No UPI app installed on this device")
                invoke.resolve(res)
                return
            }
        }

        targetActivity.runOnUiThread {
            val pa = parsedUri.getQueryParameter("pa")?.trim().orEmpty()
            if (pa.isNotEmpty()) {
                try {
                    val clipboard =
                        targetActivity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    clipboard.setPrimaryClip(ClipData.newPlainText("UPI ID", pa))
                } catch (_: Exception) {
                }
            }
            try {
                lastUpiLaunchMs = System.currentTimeMillis()
                val mode = if (directPkg != null) {
                    viewIntent.setPackage(directPkg)
                    targetActivity.startActivity(viewIntent)
                    "direct:$directPkg"
                } else {
                    val chooser = Intent.createChooser(viewIntent, "Pay with UPI app")
                    targetActivity.startActivity(chooser)
                    "android_chooser"
                }
                val res = JSObject()
                res.put("launched", true)
                res.put("mode", mode)
                if (pa.isNotEmpty()) {
                    res.put("copiedVpa", pa)
                }
                invoke.resolve(res)
            } catch (e: ActivityNotFoundException) {
                lastUpiLaunchMs = 0L
                val res = JSObject()
                res.put("launched", false)
                res.put("mode", "no_upi_app")
                if (pa.isNotEmpty()) {
                    res.put("copiedVpa", pa)
                }
                res.put("error", e.localizedMessage ?: "No UPI app installed")
                invoke.resolve(res)
            } catch (e: Exception) {
                lastUpiLaunchMs = 0L
                invoke.reject(e.localizedMessage ?: "Failed to open UPI app")
            }
        }
    }

    @Command
    fun isNotificationAccessEnabled(invoke: Invoke) {
        val res = JSObject()
        res.put("enabled", isListenerEnabled())
        invoke.resolve(res)
    }

    @Command
    fun openNotificationAccessSettings(invoke: Invoke) {
        val targetActivity = presentingActivity(invoke) ?: activity
        val intent = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        targetActivity.startActivity(intent)
        val res = JSObject()
        res.put("opened", true)
        invoke.resolve(res)
    }

    @Command
    fun openAppInfoSettings(invoke: Invoke) {
        val targetActivity = presentingActivity(invoke) ?: activity
        val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            data = Uri.parse("package:${targetActivity.packageName}")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        targetActivity.startActivity(intent)
        val res = JSObject()
        res.put("opened", true)
        invoke.resolve(res)
    }

    @Command
    fun isBatteryOptimizationIgnored(invoke: Invoke) {
        val res = JSObject()
        res.put("enabled", isBatteryUnrestricted())
        invoke.resolve(res)
    }

    @Command
    fun requestBatteryOptimization(invoke: Invoke) {
        val targetActivity = presentingActivity(invoke) ?: activity
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            try {
                val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                    data = Uri.parse("package:${targetActivity.packageName}")
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                targetActivity.startActivity(intent)
            } catch (_: Exception) {
                val fallback = Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                targetActivity.startActivity(fallback)
            }
        }
        val res = JSObject()
        res.put("opened", true)
        invoke.resolve(res)
    }

    @Command
    fun peekPendingNativeAlerts(invoke: Invoke) {
        val peeked = PeceAlertBuffer.peek(activity)
        val jsAlerts = JSArray()
        for (i in 0 until peeked.length()) {
            jsAlerts.put(peeked.get(i))
        }
        val res = JSObject()
        res.put("alerts", jsAlerts)
        invoke.resolve(res)
    }

    @Command
    fun ackPendingNativeAlerts(invoke: Invoke) {
        val args = invoke.parseArgs(AckAlertsArgs::class.java)
        val remaining = PeceAlertBuffer.ack(activity, args.alertIds.toSet())
        val res = JSObject()
        res.put("remaining", remaining)
        invoke.resolve(res)
    }

    @Command
    fun nativePlatformInfo(invoke: Invoke) {
        val prefs = activity.getSharedPreferences(PeceAlertBuffer.PREFS_NAME, Context.MODE_PRIVATE)
        val res = JSObject()
        res.put("platform", "android")
        res.put("hasQrScanner", true)
        res.put("hasNotificationListener", true)
        res.put("notificationAccessEnabled", isListenerEnabled())
        res.put("batteryOptimizationIgnored", isBatteryUnrestricted())
        res.put("serviceConnected", prefs.getBoolean(PeceAlertBuffer.KEY_SERVICE_CONNECTED, false))
        res.put("pendingAlertCount", PeceAlertBuffer.count(activity))
        invoke.resolve(res)
    }

    @Command
    fun openAutostartSettings(invoke: Invoke) {
        val targetActivity = presentingActivity(invoke) ?: activity
        val candidates = listOf(
            Intent().setComponent(
                ComponentName(
                    "com.miui.securitycenter",
                    "com.miui.permcenter.autostart.AutoStartManagementActivity"
                )
            ),
            Intent("miui.intent.action.OP_AUTO_START").addCategory(Intent.CATEGORY_DEFAULT),
            Intent().setComponent(
                ComponentName(
                    "com.coloros.safecenter",
                    "com.coloros.safecenter.permission.startup.StartupAppListActivity"
                )
            ),
            Intent().setComponent(
                ComponentName(
                    "com.oplus.safecenter",
                    "com.oplus.safecenter.permission.startup.StartupAppListActivity"
                )
            ),
            Intent().setComponent(
                ComponentName(
                    "com.iqoo.secure",
                    "com.iqoo.secure.ui.phoneoptimize.AddWhiteListActivity"
                )
            ),
            Intent().setComponent(
                ComponentName(
                    "com.vivo.permissionmanager",
                    "com.vivo.permissionmanager.activity.BgStartUpManagerActivity"
                )
            ),
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                data = Uri.parse("package:${targetActivity.packageName}")
            }
        )
        var launched = false
        for (intent in candidates) {
            try {
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (intent.resolveActivity(targetActivity.packageManager) != null) {
                    targetActivity.startActivity(intent)
                    launched = true
                    break
                }
            } catch (_: Exception) {
            }
        }
        val res = JSObject()
        res.put("opened", launched)
        invoke.resolve(res)
    }

    @Command
    fun syncBankSms(invoke: Invoke) {
        val args = invoke.parseArgs(SyncSmsArgs::class.java)
        val targetActivity = presentingActivity(invoke) ?: activity
        val granted = ContextCompat.checkSelfPermission(
            targetActivity,
            Manifest.permission.READ_SMS
        ) == PackageManager.PERMISSION_GRANTED

        if (!granted) {
            targetActivity.runOnUiThread {
                ActivityCompat.requestPermissions(
                    targetActivity,
                    arrayOf(Manifest.permission.READ_SMS),
                    REQ_READ_SMS
                )
            }
            val res = JSObject()
            res.put("granted", false)
            res.put("permissionRequested", true)
            res.put("alerts", JSArray())
            res.put("scannedCount", 0)
            invoke.resolve(res)
            return
        }

        val lookbackDays = args.days.coerceIn(1, 90)
        val cutoffMs = System.currentTimeMillis() - lookbackDays * 86_400_000L
        val alerts = JSArray()
        var scannedCount = 0

        try {
            val projection = arrayOf(
                Telephony.Sms.ADDRESS,
                Telephony.Sms.BODY,
                Telephony.Sms.DATE
            )
            val cursor = targetActivity.contentResolver.query(
                Telephony.Sms.Inbox.CONTENT_URI,
                projection,
                "${Telephony.Sms.DATE} >= ?",
                arrayOf(cutoffMs.toString()),
                "${Telephony.Sms.DATE} DESC"
            )
            cursor?.use { c ->
                val addrIdx = c.getColumnIndex(Telephony.Sms.ADDRESS)
                val bodyIdx = c.getColumnIndex(Telephony.Sms.BODY)
                val dateIdx = c.getColumnIndex(Telephony.Sms.DATE)
                while (c.moveToNext() && scannedCount < 450) {
                    scannedCount += 1
                    val sender = if (addrIdx >= 0) c.getString(addrIdx)?.trim().orEmpty() else ""
                    val body = if (bodyIdx >= 0) c.getString(bodyIdx)?.trim().orEmpty() else ""
                    val msgMs = if (dateIdx >= 0) c.getLong(dateIdx) else System.currentTimeMillis()

                    if (!PeceNotificationListenerService.isAuthenticBankSmsInboxMessage(sender, body)) {
                        continue
                    }
                    val normalizedSender = PeceNotificationListenerService.normalizeDltSender(sender)
                    val alertId = PeceNotificationListenerService.sha256Short(
                        "sms|${msgMs / 60000L}|$normalizedSender|$body"
                    )
                    val obj = JSObject()
                    obj.put("alertId", alertId)
                    obj.put("title", normalizedSender)
                    obj.put("body", body)
                    obj.put(
                        "rawText",
                        if (normalizedSender.isNotEmpty()) "$normalizedSender · $body" else body
                    )
                    obj.put("sourceApp", "Bank SMS")
                    obj.put("packageName", "android.sms")
                    obj.put("timestamp", PeceNotificationListenerService.formatIstIso(msgMs))
                    alerts.put(obj)
                }
            }
            val res = JSObject()
            res.put("granted", true)
            res.put("permissionRequested", false)
            res.put("alerts", alerts)
            res.put("scannedCount", scannedCount)
            invoke.resolve(res)
        } catch (e: Exception) {
            val res = JSObject()
            res.put("granted", true)
            res.put("permissionRequested", false)
            res.put("alerts", JSArray())
            res.put("scannedCount", scannedCount)
            res.put("error", e.localizedMessage ?: "Unable to query SMS inbox")
            invoke.resolve(res)
        }
    }

    @Command
    fun triggerHaptic(invoke: Invoke) {
        val args = invoke.parseArgs(TriggerHapticArgs::class.java)
        val style = args.style.trim().lowercase()
        val vibrator: Vibrator? = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = activity.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
                vm?.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                activity.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
        } catch (_: Exception) {
            null
        }

        if (vibrator == null || !vibrator.hasVibrator()) {
            val res = JSObject()
            res.put("triggered", false)
            invoke.resolve(res)
            return
        }

        val manufacturer = Build.MANUFACTURER.lowercase()
        val oemMutesPredefined = manufacturer.contains("xiaomi") ||
            manufacturer.contains("redmi") ||
            manufacturer.contains("poco") ||
            manufacturer.contains("oppo") ||
            manufacturer.contains("realme") ||
            manufacturer.contains("vivo") ||
            manufacturer.contains("oneplus")

        var triggered = false
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
                style == "click" &&
                !oemMutesPredefined
            ) {
                vibrator.vibrate(VibrationEffect.createPredefined(VibrationEffect.EFFECT_CLICK))
                triggered = true
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val (durationMs, amplitude) = when (style) {
                    "medium", "heavy" -> 20L to 160
                    "selection" -> 12L to 95
                    else -> 12L to 95
                }
                val resolvedAmp = if (vibrator.hasAmplitudeControl()) {
                    amplitude
                } else {
                    VibrationEffect.DEFAULT_AMPLITUDE
                }
                vibrator.vibrate(VibrationEffect.createOneShot(durationMs, resolvedAmp))
                triggered = true
            } else {
                @Suppress("DEPRECATION")
                vibrator.vibrate(if (style == "medium" || style == "heavy") 20L else 12L)
                triggered = true
            }
        } catch (_: Exception) {
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    vibrator.vibrate(
                        VibrationEffect.createOneShot(12L, VibrationEffect.DEFAULT_AMPLITUDE)
                    )
                    triggered = true
                }
            } catch (_: Exception) {
            }
        }

        val res = JSObject()
        res.put("triggered", triggered)
        invoke.resolve(res)
    }
}
