package com.pece.nativebridge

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
import android.provider.Settings
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.NotificationManagerCompat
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
}

@InvokeArg
internal class AckAlertsArgs {
    var alertIds: List<String> = emptyList()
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

    @Command
    fun launchUpiIntent(invoke: Invoke) {
        val args = invoke.parseArgs(LaunchUpiArgs::class.java)
        val targetActivity = presentingActivity(invoke) ?: activity
        val parsedUri = Uri.parse(args.uri)
        val viewIntent = Intent(Intent.ACTION_VIEW, parsedUri)
        val pm = targetActivity.packageManager
        val handlers = pm.queryIntentActivities(viewIntent, PackageManager.MATCH_DEFAULT_ONLY)

        if (handlers.isEmpty() && viewIntent.resolveActivity(pm) == null) {
            val res = JSObject()
            res.put("launched", false)
            res.put("mode", "no_upi_app")
            res.put("error", "No UPI app installed on this device")
            invoke.resolve(res)
            return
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
                val chooser = Intent.createChooser(viewIntent, "Pay with UPI app")
                targetActivity.startActivity(chooser)
                val res = JSObject()
                res.put("launched", true)
                res.put("mode", "android_intent")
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
}
