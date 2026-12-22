package com.atho.vnasyik

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.result.ActivityResult
import androidx.core.app.NotificationManagerCompat
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONObject

/**
 * Bridge for Terjemah Layar. The service owns the MediaProjection session,
 * the floating trigger, and the native overlay; the plugin only turns
 * activity results and commands into status replies.
 */
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications")])
class ScreenTranslatePlugin(private val activity: Activity) : Plugin(activity) {
    private fun hasNotificationPermission(): Boolean =
        Build.VERSION.SDK_INT < 33 || getPermissionState("notifications") == PermissionState.GRANTED

    private fun notificationsAllowed(): Boolean =
        hasNotificationPermission() && NotificationManagerCompat.from(activity).areNotificationsEnabled()

    private fun overlayAllowed(): Boolean = Settings.canDrawOverlays(activity)

    private fun statusObject(error: String? = null): JSObject = JSObject()
        .put("running", ScreenTranslateService.isRunning())
        .put("overlayPermission", overlayAllowed())
        .put("notifications", notificationsAllowed())
        .put("error", error ?: JSONObject.NULL)

    @Command
    fun status(invoke: Invoke) {
        invoke.resolve(statusObject())
    }

    @Command
    fun startSession(invoke: Invoke) {
        if (ScreenTranslateService.isRunning()) {
            invoke.resolve(statusObject())
            return
        }
        if (!hasNotificationPermission()) {
            requestPermissionForAlias("notifications", invoke, "notificationResult")
            return
        }
        checkChromeAndOverlay(invoke)
    }

    @PermissionCallback
    fun notificationResult(invoke: Invoke) {
        if (!hasNotificationPermission()) {
            invoke.resolve(statusObject("notifications"))
            return
        }
        checkChromeAndOverlay(invoke)
    }

    private fun checkChromeAndOverlay(invoke: Invoke) {
        if (!notificationsAllowed()) {
            invoke.resolve(statusObject("notifications"))
            return
        }
        if (!overlayAllowed()) {
            try {
                val intent = Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:${activity.packageName}")
                )
                startActivityForResult(invoke, intent, "overlayResult")
            } catch (_: Exception) {
                invoke.resolve(statusObject("permission"))
            }
            return
        }
        requestProjection(invoke)
    }

    @ActivityCallback
    fun overlayResult(invoke: Invoke, result: ActivityResult) {
        if (!overlayAllowed()) {
            // The settings screen returns with no result payload; report the
            // still-missing permission so the panel can keep guiding the user.
            invoke.resolve(statusObject())
            return
        }
        checkChromeAndOverlay(invoke)
    }

    private fun requestProjection(invoke: Invoke) {
        if (ScreenTranslateService.isStartingOrRunning()) {
            invoke.resolve(statusObject())
            return
        }
        if (!ScreenTranslateService.reserveStart { error ->
                val reply = statusObject(error)
                invoke.resolve(reply)
            }) {
            invoke.resolve(statusObject("busy"))
            return
        }
        try {
            val manager = activity.getSystemService(MediaProjectionManager::class.java)
            startActivityForResult(invoke, manager.createScreenCaptureIntent(), "projectionResult")
        } catch (_: Exception) {
            ScreenTranslateService.completeStart("failed")
        }
    }

    @ActivityCallback
    fun projectionResult(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode != Activity.RESULT_OK || result.data == null) {
            ScreenTranslateService.completeStart("consent_cancelled")
            return
        }
        try {
            val intent = Intent(activity, ScreenTranslateService::class.java).apply {
                action = ScreenTranslateService.ACTION_START
                putExtra("consent", result.data)
                putExtra("resultCode", result.resultCode)
            }
            if (Build.VERSION.SDK_INT >= 26) activity.startForegroundService(intent)
            else activity.startService(intent)
        } catch (_: Exception) {
            ScreenTranslateService.completeStart("failed")
        }
    }

    @Command
    fun stopSession(invoke: Invoke) {
        ScreenTranslateService.stop(activity)
        invoke.resolve(statusObject())
    }

    @Command
    fun captureFrame(invoke: Invoke) {
        ScreenTranslateService.captureFrame { dataUrl, error ->
            invoke.resolve(
                JSObject()
                    .put("dataUrl", dataUrl ?: JSONObject.NULL)
                    .put("error", error ?: JSONObject.NULL)
            )
        }
    }

    @Command
    fun showResult(invoke: Invoke) {
        val payload = invoke.getArgs().optString("payload", "")
        if (payload.isNotEmpty()) ScreenTranslateService.showResult(payload)
        invoke.resolve()
    }

    @Command
    fun showError(invoke: Invoke) {
        val code = invoke.getArgs().optString("code", "")
        val message = invoke.getArgs().optString("message", "")
        if (code.isNotEmpty() || message.isNotEmpty()) ScreenTranslateService.showError(code, message)
        invoke.resolve()
    }

    @Command
    fun setBusy(invoke: Invoke) {
        val busy = invoke.getArgs().optBoolean("busy", false)
        ScreenTranslateService.setBusy(busy)
        invoke.resolve()
    }

    @Command
    fun consumeTrigger(invoke: Invoke) {
        val trigger = ScreenTranslateService.consumeTrigger()
        val cropUpdate = ScreenTranslateService.consumePendingCrop()
        val autoModeUpdate = ScreenTranslateService.consumePendingAutoMode()
        val reply = JSObject()
            .put("triggered", trigger != TRIGGER_NONE)
            .put("auto", trigger == TRIGGER_AUTO)
        if (cropUpdate != null) {
            val crop = JSObject()
                .put("left", cropUpdate.crop.left.toDouble())
                .put("top", cropUpdate.crop.top.toDouble())
                .put("right", cropUpdate.crop.right.toDouble())
                .put("bottom", cropUpdate.crop.bottom.toDouble())
            reply.put(
                "cropUpdate",
                JSObject()
                    .put("gameId", cropUpdate.gameId)
                    .put("crop", crop),
            )
        } else {
            reply.put("cropUpdate", JSONObject.NULL)
        }
        if (autoModeUpdate != null) {
            reply.put("autoModeUpdate", autoModeUpdate)
        } else {
            reply.put("autoModeUpdate", JSONObject.NULL)
        }
        invoke.resolve(reply)
    }

    @Command
    fun speak(invoke: Invoke) {
        val text = invoke.getArgs().optString("text", "").trim()
        if (text.isEmpty()) {
            invoke.resolve(JSObject().put("ok", false).put("error", "empty"))
            return
        }
        ScreenTranslateService.speakJapanese(activity.applicationContext, text) { error ->
            invoke.resolve(
                JSObject()
                    .put("ok", error == null)
                    .put("error", error ?: JSONObject.NULL)
            )
        }
    }

    @Command
    fun ankiAvailable(invoke: Invoke) {
        val available = ScreenTranslateService.isAnkiInstalled(activity.applicationContext)
        invoke.resolve(JSObject().put("available", available))
    }

    @Command
    fun ankiShare(invoke: Invoke) {
        val args = invoke.getArgs()
        val error = ScreenTranslateService.shareToAnki(
            activity.applicationContext,
            args.optString("expression", ""),
            args.optString("reading", ""),
            args.optString("meaning", ""),
            args.optString("sentence", ""),
            args.optString("translation", ""),
            args.optString("explanation", ""),
        )
        invoke.resolve(
            JSObject()
                .put("ok", error == null)
                .put("error", error ?: JSONObject.NULL)
        )
    }

    @Command
    fun syncConfig(invoke: Invoke) {
        val args = invoke.getArgs()
        val crop = args.optJSONObject("crop")
        val language = normalizeOverlayLanguage(args.optString("language", "en"))
        activity.applicationContext
            .getSharedPreferences(ScreenTranslateService.PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(ScreenTranslateService.PREF_LANGUAGE, language)
            .apply()
        ScreenTranslateService.updateConfig(
            cropLeft = crop?.optDouble("left", 0.05)?.toFloat() ?: 0.05f,
            cropTop = crop?.optDouble("top", 0.58)?.toFloat() ?: 0.58f,
            cropRight = crop?.optDouble("right", 0.95)?.toFloat() ?: 0.95f,
            cropBottom = crop?.optDouble("bottom", 0.94)?.toFloat() ?: 0.94f,
            furiganaMode = args.optString("furiganaMode", "kana"),
            translationPosition = args.optString("translationPosition", "auto"),
            showGrammar = args.optBoolean("showGrammar", true),
            autoMode = args.optBoolean("autoMode", false),
            autoPaused = args.optBoolean("autoPaused", false),
            autoIntervalMs = args.optLong("autoIntervalMs", 400L).coerceIn(200L, 5000L),
            autoSettleMs = args.optLong("autoSettleMs", 700L).coerceIn(300L, 5000L),
            language = language,
            gameId = args.optString("gameId", ""),
            gameTitle = args.optString("gameTitle", ""),
        )
        invoke.resolve()
    }
}
