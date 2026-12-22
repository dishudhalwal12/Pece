package com.kharch.kharch_mobile

import android.content.Context
import android.util.Log
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONArray
import org.json.JSONObject
import java.io.OutputStreamWriter
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.TimeUnit

class NotificationSyncWorker(
    appContext: Context,
    workerParams: WorkerParameters
) : Worker(appContext, workerParams) {

    companion object {
        private const val TAG = "KharchSyncWorker"
        private const val QUEUE_PREFS_NAME = "KharchPendingEvents"
        private const val KEY_PENDING_EVENTS = "pending_events"
        private const val MAX_QUEUE_SIZE = 100
        private const val UNIQUE_WORK_NAME = "kharch_notification_sync"
        private val queueLock = Any()

        fun enqueueEvent(context: Context, eventJson: JSONObject) {
            synchronized(queueLock) {
                val queuePrefs = context.getSharedPreferences(QUEUE_PREFS_NAME, Context.MODE_PRIVATE)
                val raw = queuePrefs.getString(KEY_PENDING_EVENTS, "[]") ?: "[]"
                val array = try {
                    JSONArray(raw)
                } catch (_: Exception) {
                    JSONArray()
                }

                val newKey = eventJson.optString("idempotencyKey", "")
                val updated = JSONArray()
                for (i in 0 until array.length()) {
                    val existing = array.optJSONObject(i) ?: continue
                    if (newKey.isNotEmpty() && existing.optString("idempotencyKey", "") == newKey) {
                        // Deduplicate by idempotencyKey
                        continue
                    }
                    updated.put(existing)
                }
                updated.put(eventJson)

                // Cap at MAX_QUEUE_SIZE (keep newest)
                val capped = JSONArray()
                val startIdx = maxOf(0, updated.length() - MAX_QUEUE_SIZE)
                for (i in startIdx until updated.length()) {
                    capped.put(updated.getJSONObject(i))
                }

                queuePrefs.edit().putString(KEY_PENDING_EVENTS, capped.toString()).apply()

                val nativePrefs = context.getSharedPreferences(
                    KharchNotificationListenerService.PREFS_NAME,
                    Context.MODE_PRIVATE
                )
                nativePrefs.edit()
                    .putInt(KharchNotificationListenerService.KEY_PENDING_QUEUE_COUNT, capped.length())
                    .apply()
            }

            enqueueFlush(context)
        }

        fun enqueueFlush(context: Context) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.CONNECTED)
                .build()

            val request = OneTimeWorkRequestBuilder<NotificationSyncWorker>()
                .setConstraints(constraints)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build()

            WorkManager.getInstance(context).enqueueUniqueWork(
                UNIQUE_WORK_NAME,
                ExistingWorkPolicy.REPLACE,
                request
            )
        }

        fun getPendingCount(context: Context): Int {
            synchronized(queueLock) {
                val queuePrefs = context.getSharedPreferences(QUEUE_PREFS_NAME, Context.MODE_PRIVATE)
                val raw = queuePrefs.getString(KEY_PENDING_EVENTS, "[]") ?: "[]"
                return try {
                    JSONArray(raw).length()
                } catch (_: Exception) {
                    0
                }
            }
        }
    }

    override fun doWork(): Result {
        val nativePrefs = applicationContext.getSharedPreferences(
            KharchNotificationListenerService.PREFS_NAME,
            Context.MODE_PRIVATE
        )
        val token = nativePrefs.getString(KharchNotificationListenerService.KEY_AUTH_TOKEN, null)
        var backendUrl = nativePrefs.getString(
            KharchNotificationListenerService.KEY_BACKEND_URL,
            "https://kharch2026.vercel.app"
        ) ?: "https://kharch2026.vercel.app"

        if (token.isNullOrBlank()) {
            Log.w(TAG, "No auth_token available yet; retrying later")
            nativePrefs.edit()
                .putString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "NO_AUTH_TOKEN")
                .apply()
            return Result.retry()
        }

        val eventsToSend: JSONArray
        synchronized(queueLock) {
            val queuePrefs = applicationContext.getSharedPreferences(QUEUE_PREFS_NAME, Context.MODE_PRIVATE)
            val raw = queuePrefs.getString(KEY_PENDING_EVENTS, "[]") ?: "[]"
            eventsToSend = try {
                JSONArray(raw)
            } catch (_: Exception) {
                JSONArray()
            }
        }

        if (eventsToSend.length() == 0) {
            nativePrefs.edit()
                .putInt(KharchNotificationListenerService.KEY_PENDING_QUEUE_COUNT, 0)
                .apply()
            return Result.success()
        }

        backendUrl = backendUrl.trimEnd('/')
        val endpoint = "$backendUrl/api/notifications/sync"

        return try {
            val url = URL(endpoint)
            val conn = url.openConnection() as HttpURLConnection
            conn.requestMethod = "POST"
            conn.setRequestProperty("Content-Type", "application/json")
            conn.setRequestProperty("Authorization", "Bearer $token")
            conn.doOutput = true
            conn.connectTimeout = 30000
            conn.readTimeout = 30000

            val body = JSONObject().apply {
                put("events", eventsToSend)
            }

            OutputStreamWriter(conn.outputStream).use { writer ->
                writer.write(body.toString())
                writer.flush()
            }

            val code = conn.responseCode
            conn.disconnect()

            when {
                code in 200..299 -> {
                    val syncedKeys = HashSet<String>()
                    for (i in 0 until eventsToSend.length()) {
                        val key = eventsToSend.optJSONObject(i)?.optString("idempotencyKey", "") ?: ""
                        if (key.isNotEmpty()) syncedKeys.add(key)
                    }
                    removeSyncedKeys(syncedKeys)

                    nativePrefs.edit()
                        .putLong(KharchNotificationListenerService.KEY_LAST_SYNC_TIMESTAMP, System.currentTimeMillis())
                        .putString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "OK")
                        .apply()

                    Log.d(TAG, "Batch synced ${eventsToSend.length()} notification(s) (HTTP $code)")
                    Result.success()
                }

                code == 401 -> {
                    nativePrefs.edit()
                        .putString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "AUTH_EXPIRED")
                        .apply()
                    Log.e(TAG, "Auth expired (HTTP 401) while syncing notifications")
                    Result.failure()
                }

                else -> {
                    nativePrefs.edit()
                        .putString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "RETRY_HTTP_$code")
                        .apply()
                    Log.w(TAG, "Sync returned HTTP $code; scheduling retry")
                    Result.retry()
                }
            }
        } catch (e: Exception) {
            nativePrefs.edit()
                .putString(KharchNotificationListenerService.KEY_LAST_SYNC_STATUS, "RETRY_NETWORK")
                .apply()
            Log.e(TAG, "Network error syncing notifications: ${e.message}")
            Result.retry()
        }
    }

    private fun removeSyncedKeys(syncedKeys: Set<String>) {
        synchronized(queueLock) {
            val queuePrefs = applicationContext.getSharedPreferences(QUEUE_PREFS_NAME, Context.MODE_PRIVATE)
            val raw = queuePrefs.getString(KEY_PENDING_EVENTS, "[]") ?: "[]"
            val current = try {
                JSONArray(raw)
            } catch (_: Exception) {
                JSONArray()
            }

            val remaining = JSONArray()
            for (i in 0 until current.length()) {
                val obj = current.optJSONObject(i) ?: continue
                val key = obj.optString("idempotencyKey", "")
                if (key.isEmpty() || !syncedKeys.contains(key)) {
                    remaining.put(obj)
                }
            }

            queuePrefs.edit().putString(KEY_PENDING_EVENTS, remaining.toString()).apply()

            val nativePrefs = applicationContext.getSharedPreferences(
                KharchNotificationListenerService.PREFS_NAME,
                Context.MODE_PRIVATE
            )
            nativePrefs.edit()
                .putInt(KharchNotificationListenerService.KEY_PENDING_QUEUE_COUNT, remaining.length())
                .apply()
        }
    }
}
