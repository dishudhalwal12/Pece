package com.kharch.kharch_mobile

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private val CHANNEL = "com.kharch.companion/bridge"

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL).setMethodCallHandler { call, result ->
            when (call.method) {
                "isNotificationListenerGranted" -> {
                    val packageName = context.packageName
                    val enabledPackages = NotificationManagerCompat.getEnabledListenerPackages(context)
                    val isGranted = enabledPackages.contains(packageName)
                    result.success(isGranted)
                }

                "openNotificationSettings" -> {
                    try {
                        val intent = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
                        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        startActivity(intent)
                        result.success(true)
                    } catch (e: Exception) {
                        result.error("ERROR", e.message, null)
                    }
                }

                "openAppInfoSettings" -> {
                    try {
                        val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                            data = Uri.parse("package:$packageName")
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        }
                        startActivity(intent)
                        result.success(true)
                    } catch (e: Exception) {
                        result.error("ERROR", e.message, null)
                    }
                }

                "isBatteryOptimizationIgnored" -> {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
                        val isIgnoring = pm.isIgnoringBatteryOptimizations(packageName)
                        result.success(isIgnoring)
                    } else {
                        result.success(true)
                    }
                }

                "requestBatteryOptimization" -> {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                        try {
                            val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                                data = Uri.parse("package:$packageName")
                                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            }
                            startActivity(intent)
                            result.success(true)
                        } catch (e: Exception) {
                            // Fallback to general battery settings
                            try {
                                val intent = Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                                startActivity(intent)
                                result.success(true)
                            } catch (fallbackEx: Exception) {
                                result.error("ERROR", fallbackEx.message, null)
                            }
                        }
                    } else {
                        result.success(true)
                    }
                }

                "saveServerConfig" -> {
                    val token = call.argument<String>("token")
                    val backendUrl = call.argument<String>("backendUrl")
                    val prefs = getSharedPreferences(KharchNotificationListenerService.PREFS_NAME, Context.MODE_PRIVATE)
                    prefs.edit().apply {
                        if (token != null) putString(KharchNotificationListenerService.KEY_AUTH_TOKEN, token)
                        if (backendUrl != null) putString(KharchNotificationListenerService.KEY_BACKEND_URL, backendUrl)
                        apply()
                    }
                    result.success(true)
                }

                "flushPendingNotifications" -> {
                    NotificationSyncWorker.enqueueFlush(applicationContext)
                    result.success(true)
                }

                "scanQrCode" -> {
                    val options = GmsBarcodeScannerOptions.Builder()
                        .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                        .enableAutoZoom()
                        .build()
                    val scanner = GmsBarcodeScanning.getClient(this, options)
                    scanner.startScan()
                        .addOnSuccessListener { barcode ->
                            result.success(barcode.rawValue)
                        }
                        .addOnCanceledListener {
                            result.success(null)
                        }
                        .addOnFailureListener { e ->
                            result.error("SCAN_ERROR", e.message, null)
                        }
                }

                "getPipelineDebugStatus" -> {
                    val prefs = getSharedPreferences(KharchNotificationListenerService.PREFS_NAME, Context.MODE_PRIVATE)
                    val token = prefs.getString(KharchNotificationListenerService.KEY_AUTH_TOKEN, null)
                    val status = hashMapOf<String, Any?>(
                        "service_connected" to prefs.getBoolean(KharchNotificationListenerService.KEY_SERVICE_CONNECTED, false),
                        "service_connected_at" to prefs.getLong(KharchNotificationListenerService.KEY_SERVICE_CONNECTED_AT, 0L),
                        "last_notification_seen_at" to prefs.getLong(KharchNotificationListenerService.KEY_LAST_NOTIFICATION_SEEN_AT, 0L),
                        "last_captured_package" to prefs.getString(KharchNotificationListenerService.KEY_LAST_CAPTURED_PACKAGE, null),
                        "last_sync_status" to prefs.getString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "IDLE"),
                        "last_sync_timestamp" to prefs.getLong(KharchNotificationListenerService.KEY_LAST_SYNC_TIMESTAMP, 0L),
                        "pending_queue_count" to NotificationSyncWorker.getPendingCount(applicationContext),
                        "has_auth_token" to !token.isNullOrBlank(),
                        "backend_url" to prefs.getString(KharchNotificationListenerService.KEY_BACKEND_URL, "https://kharch2026.vercel.app")
                    )
                    result.success(status)
                }

                else -> result.notImplemented()
            }
        }
    }
}
