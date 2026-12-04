package com.pece.nativebridge

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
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
        val detail = JSONObject()
            .put("returnedFromUpi", returnedFromUpi)
            .put("pendingAlertCount", PeceAlertBuffer.count(activity))
        dispatchWindowEvent("pece:app-resumed", detail)

        val pluginPayload = JSObject()
        pluginPayload.put("returnedFromUpi", returnedFromUpi)
        pluginPayload.put("pendingAlertCount", PeceAlertBuffer.count(activity))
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
        val flat = Settings.Secure.getString(
            activity.contentResolver,
            "enabled_notification_listeners"
        ) ?: return false
        val expected = ComponentName(activity, PeceNotificationListenerService::class.java)
            .flattenToString()
        return flat.split(':').any { it.trim().equals(expected, ignoreCase = true) }
    }

    @Command
    fun scanUpiQr(invoke: app.tauri.plugin.Invoke) {
        val options = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
            .enableAutoZoom()
            .build()
        val scanner = GmsBarcodeScanning.getClient(activity, options)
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
    }

    @Command
    fun launchUpiIntent(invoke: app.tauri.plugin.Invoke) {
        val args = invoke.parseArgs(LaunchUpiArgs::class.java)
        val parsedUri = Uri.parse(args.uri)
        val viewIntent = Intent(Intent.ACTION_VIEW, parsedUri)
        if (viewIntent.resolveActivity(activity.packageManager) == null) {
            invoke.reject("No UPI app installed on this device")
            return
        }
        lastUpiLaunchMs = System.currentTimeMillis()
        val chooser = Intent.createChooser(viewIntent, "Pay with UPI app")
        activity.startActivity(chooser)
        val res = JSObject()
        res.put("launched", true)
        res.put("mode", "android_intent")
        invoke.resolve(res)
    }

    @Command
    fun isNotificationAccessEnabled(invoke: app.tauri.plugin.Invoke) {
        val res = JSObject()
        res.put("enabled", isListenerEnabled())
        invoke.resolve(res)
    }

    @Command
    fun openNotificationAccessSettings(invoke: app.tauri.plugin.Invoke) {
        val intent = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activity.startActivity(intent)
        val res = JSObject()
        res.put("opened", true)
        invoke.resolve(res)
    }

    @Command
    fun drainPendingNativeAlerts(invoke: app.tauri.plugin.Invoke) {
        val drained = PeceAlertBuffer.drain(activity)
        val jsAlerts = JSArray()
        for (i in 0 until drained.length()) {
            jsAlerts.put(drained.get(i))
        }
        val res = JSObject()
        res.put("alerts", jsAlerts)
        invoke.resolve(res)
    }

    @Command
    fun nativePlatformInfo(invoke: app.tauri.plugin.Invoke) {
        val res = JSObject()
        res.put("platform", "android")
        res.put("hasQrScanner", true)
        res.put("hasNotificationListener", true)
        res.put("notificationAccessEnabled", isListenerEnabled())
        invoke.resolve(res)
    }
}
