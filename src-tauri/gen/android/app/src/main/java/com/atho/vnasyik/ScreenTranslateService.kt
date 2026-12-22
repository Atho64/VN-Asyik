package com.atho.vnasyik

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.hardware.input.InputManager
import android.media.AudioAttributes
import android.media.Image
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.LocaleList
import android.os.Looper
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.ForegroundColorSpan
import android.util.Base64
import android.util.Log
import android.view.Display
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.util.Locale
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

private enum class PanelMode { NORMAL, TEXT_AREA, CAPTURE_PREVIEW }

/**
 * Continuous MediaProjection session plus the native SYSTEM_ALERT_WINDOW
 * overlay for Terjemah Layar. The overlay window is click-through; the
 * floating button and result panel are separate, small touchable windows.
 */
class ScreenTranslateService : Service() {
    companion object {
        const val ACTION_START = "com.atho.vnasyik.SCREEN_TRANSLATE_START"
        const val ACTION_STOP = "com.atho.vnasyik.SCREEN_TRANSLATE_STOP"
        private const val CHANNEL = "vn_asyik_screen_translate"
        private const val NOTIFICATION = 2028
        const val PREFS = "screen_translate_overlay"
        const val PREF_LANGUAGE = "app_language"
        private const val PREF_X = "floating_x"
        private const val PREF_Y = "floating_y"
        private const val CAPTURE_DELAY_MS = 180L
        private const val OVERLAY_SETTLE_DELAY_MS = 350L
        private const val TAG = "ScreenTranslate"
        private const val ANKI_DROID_PACKAGE = "com.ichi2.anki"

        @Volatile private var running = false
        @Volatile private var starting = false
        // Manual taps (bubble / panel) and Auto Mode settle triggers are kept
        // apart: manual always runs one full analysis, auto dedupes by text.
        private val triggers = TriggerQueue()
        @Volatile private var busy = false
        @Volatile private var instance: ScreenTranslateService? = null
        @Volatile private var cropLeft = 0.05f
        @Volatile private var cropTop = 0.58f
        @Volatile private var cropRight = 0.95f
        @Volatile private var cropBottom = 0.94f
        @Volatile private var currentGameId: String? = null
        @Volatile private var currentGameTitle: String? = null
        @Volatile private var pendingCropUpdate: PendingCropUpdate? = null
        @Volatile private var pendingAutoModeUpdate: Boolean? = null
        @Volatile private var furiganaMode = "kana"
        @Volatile private var translationPosition = "auto"
        @Volatile private var showGrammarDefault = true
        @Volatile private var autoMode = false
        @Volatile private var autoPaused = false
        @Volatile private var autoIntervalMs = 400L
        @Volatile private var autoSettleMs = 700L
        @Volatile private var appLanguage = "en"
        private var startCallback: ((String?) -> Unit)? = null
        private val ttsExecutor = Executors.newSingleThreadExecutor()
        @Volatile private var ttsEngine: TextToSpeech? = null
        @Volatile private var ttsInitialized = false

        @Synchronized fun isRunning(): Boolean = running

        @Synchronized fun isStartingOrRunning(): Boolean = starting || running

        @Synchronized fun reserveStart(callback: (String?) -> Unit): Boolean {
            if (starting || running) return false
            starting = true
            startCallback = callback
            return true
        }

        @Synchronized fun completeStart(error: String?) {
            starting = false
            running = error == null
            val callback = startCallback
            startCallback = null
            callback?.invoke(error)
        }

        @Synchronized fun markStopped() {
            running = false
            starting = false
            triggers.clear()
            pendingCropUpdate = null
            pendingAutoModeUpdate = null
            startCallback?.invoke("cancelled")
            startCallback = null
        }

        fun stop(context: Context) {
            val target = instance
            markStopped()
            target?.beginShutdown("stopped")
            try {
                context.stopService(Intent(context, ScreenTranslateService::class.java))
            } catch (_: Exception) {
            }
        }

        fun consumeTrigger(): Int {
            val result = triggers.consume(busy)
            if (result != TRIGGER_NONE) {
                Log.i(TAG, if (result == TRIGGER_AUTO) "trigger auto" else "trigger manual")
            }
            return result
        }

        @Synchronized internal fun stageCropUpdate(update: PendingCropUpdate) {
            pendingCropUpdate = update
        }

        @Synchronized internal fun consumePendingCrop(): PendingCropUpdate? {
            val update = pendingCropUpdate
            pendingCropUpdate = null
            return update
        }

        @Synchronized internal fun stageAutoModeUpdate(enabled: Boolean) {
            pendingAutoModeUpdate = enabled
        }

        @Synchronized internal fun consumePendingAutoMode(): Boolean? {
            val update = pendingAutoModeUpdate
            pendingAutoModeUpdate = null
            return update
        }

        fun setBusy(value: Boolean) {
            busy = value
            instance?.applyBusy(value)
        }

        fun captureFrame(callback: (String?, String?) -> Unit) {
            val service = instance
            if (service == null || !running) {
                callback(null, "not_running")
                return
            }
            service.requestCapture(callback)
        }

        fun showResult(payload: String) {
            instance?.renderResult(payload)
        }

        fun showError(code: String, message: String) {
            instance?.renderError(code, message)
        }

        fun updateConfig(
            cropLeft: Float,
            cropTop: Float,
            cropRight: Float,
            cropBottom: Float,
            furiganaMode: String,
            translationPosition: String,
            showGrammar: Boolean,
            autoMode: Boolean,
            autoPaused: Boolean,
            autoIntervalMs: Long,
            autoSettleMs: Long,
            language: String = "en",
            gameId: String = "",
            gameTitle: String = "",
        ) {
            val crop = normalizeOverlayCrop(OverlayCrop(cropLeft, cropTop, cropRight, cropBottom))
            val prevCrop = OverlayCrop(this.cropLeft, this.cropTop, this.cropRight, this.cropBottom)
            val prevAutoActive = this.autoMode && !this.autoPaused
            val prevGameId = this.currentGameId
            this.cropLeft = crop.left
            this.cropTop = crop.top
            this.cropRight = crop.right
            this.cropBottom = crop.bottom
            this.currentGameId = gameId.trim().ifEmpty { null }
            this.currentGameTitle = gameTitle.trim().ifEmpty { null }
            this.furiganaMode = furiganaMode
            this.translationPosition = translationPosition
            this.showGrammarDefault = showGrammar
            this.autoMode = autoMode
            this.autoPaused = autoPaused
            this.autoIntervalMs = autoIntervalMs
            this.autoSettleMs = autoSettleMs
            val nextAutoActive = this.autoMode && !this.autoPaused
            val shouldResetAuto = (nextAutoActive && !prevAutoActive) ||
                (nextAutoActive && (crop != prevCrop || this.currentGameId != prevGameId))
            val nextLanguage = normalizeOverlayLanguage(language)
            val languageChanged = nextLanguage != appLanguage
            appLanguage = nextLanguage
            Log.i(
                TAG,
                "config auto=$autoMode paused=$autoPaused interval=$autoIntervalMs settle=$autoSettleMs crop=${crop.left},${crop.top},${crop.right},${crop.bottom}",
            )
            instance?.onConfigUpdated(languageChanged, shouldResetAuto)
        }

        fun isAnkiInstalled(context: Context): Boolean {
            return try {
                if (Build.VERSION.SDK_INT >= 33) {
                    context.packageManager.getPackageInfo(
                        ANKI_DROID_PACKAGE,
                        PackageManager.PackageInfoFlags.of(0L),
                    )
                } else {
                    @Suppress("DEPRECATION")
                    context.packageManager.getPackageInfo(ANKI_DROID_PACKAGE, 0)
                }
                true
            } catch (_: Exception) {
                false
            }
        }

        fun shareToAnki(
            context: Context,
            expression: String,
            reading: String,
            meaning: String,
            sentence: String,
            translation: String,
            explanation: String,
        ): String? {
            if (expression.isBlank()) return "empty"
            if (!isAnkiInstalled(context)) return "not_installed"
            val parts = mutableListOf<String>()
            if (reading.isNotBlank()) parts.add("$expression [$reading]") else parts.add(expression)
            if (meaning.isNotBlank()) parts.add(meaning)
            if (explanation.isNotBlank()) parts.add(explanation)
            if (sentence.isNotBlank()) parts.add(sentence)
            if (translation.isNotBlank()) parts.add(translation)
            return try {
                val intent = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    setPackage(ANKI_DROID_PACKAGE)
                    putExtra(Intent.EXTRA_SUBJECT, expression.trim())
                    putExtra(Intent.EXTRA_TEXT, parts.joinToString("\n"))
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                context.startActivity(intent)
                null
            } catch (_: Exception) {
                "failed"
            }
        }

        fun speakJapanese(context: Context, text: String, callback: (String?) -> Unit) {
            val cleaned = text.trim()
            if (cleaned.isEmpty()) {
                callback("empty")
                return
            }
            ttsExecutor.execute {
                try {
                    var engine = ttsEngine
                    if (engine == null || !ttsInitialized) {
                        val latch = CountDownLatch(1)
                        var initStatus = TextToSpeech.ERROR
                        engine = TextToSpeech(context.applicationContext) { status ->
                            initStatus = status
                            latch.countDown()
                        }
                        val ready = latch.await(4000, TimeUnit.MILLISECONDS)
                        if (!ready || initStatus != TextToSpeech.SUCCESS) {
                            runCatching { engine.shutdown() }
                            ttsEngine = null
                            ttsInitialized = false
                            callback("tts_failed")
                            return@execute
                        }
                        if (Build.VERSION.SDK_INT >= 21) {
                            engine.setAudioAttributes(
                                AudioAttributes.Builder()
                                    .setUsage(AudioAttributes.USAGE_MEDIA)
                                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                                    .build()
                            )
                        }
                        ttsEngine = engine
                        ttsInitialized = true
                    }
                    val langResult = engine.setLanguage(Locale.JAPANESE)
                    if (langResult == TextToSpeech.LANG_MISSING_DATA ||
                        langResult == TextToSpeech.LANG_NOT_SUPPORTED
                    ) {
                        callback("no_voice")
                        return@execute
                    }
                    if (Build.VERSION.SDK_INT >= 21) {
                        val voices = engine.voices
                        if (voices != null) {
                            val jaVoices = voices.filter { it.locale.language == "ja" }
                            val offlineVoice = jaVoices.firstOrNull { voice ->
                                !voice.isNetworkConnectionRequired &&
                                    !voice.features.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED)
                            }
                            if (offlineVoice != null) {
                                engine.voice = offlineVoice
                            } else if (jaVoices.isNotEmpty() || engine.voice?.isNetworkConnectionRequired == true) {
                                callback("no_voice")
                                return@execute
                            }
                        }
                    }
                    val rc = engine.speak(
                        cleaned,
                        TextToSpeech.QUEUE_FLUSH,
                        null,
                        "vn_asyik_${System.currentTimeMillis()}",
                    )
                    if (rc != TextToSpeech.SUCCESS) {
                        ttsInitialized = false
                        callback("tts_failed")
                    } else {
                        callback(null)
                    }
                } catch (_: Exception) {
                    ttsInitialized = false
                    callback("tts_failed")
                }
            }
        }
    }

    private data class NormRect(val x: Float, val y: Float, val width: Float, val height: Float) {
        fun toNormBox(): NormBox = NormBox(x, y, width, height)
    }
    private data class GrammarPoint(val pattern: String, val explanation: String)
    private data class Word(
        val surface: String,
        val reading: String,
        val romaji: String,
        val pitch: String,
        val meaning: String,
        val explanation: String,
        val dictionary: String,
        val bbox: NormRect?,
        val ruby: String,
        val rubyRomaji: String,
        val rubyBox: NormRect?,
    )

    private val main = Handler(Looper.getMainLooper())
    private lateinit var workerThread: HandlerThread
    private lateinit var worker: Handler
    private lateinit var windowManager: WindowManager
    private lateinit var displayManager: DisplayManager
    private val session = UUID.randomUUID().toString()
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var latest: Image? = null
    @Volatile private var captureWidth = 0
    @Volatile private var captureHeight = 0
    @Volatile private var contentVisible = true
    @Volatile private var ending = false

    private var canvasView: TranslateOverlayView? = null
    private var paintLayer: FrameLayout? = null
    private var captionBox: LinearLayout? = null
    private var caption: TextView? = null
    private var currentCaptionText: CharSequence? = null
    private var captionIsError = false
    private var panelView: ScrollView? = null
    private var panelParams: WindowManager.LayoutParams? = null
    private var fabContainer: LinearLayout? = null
    private var fabView: TextView? = null
    private var autoToggleView: TextView? = null
    private var fabParams: WindowManager.LayoutParams? = null
    private val wordHitViews = mutableListOf<View>()
    private var wordPopupView: LinearLayout? = null
    private var wordPopupParams: WindowManager.LayoutParams? = null
    private var overlayInstalled = false
    @Volatile private var localizedResources: Resources? = null
    @Volatile private var localizedResourcesLanguage: String? = null
    private var lastResultPayload: String? = null
    private var lastErrorCode: String? = null
    private var lastErrorMessage: String = ""

    private var panelMode = PanelMode.NORMAL
    private var panelTitle: TextView? = null
    private var panelMeta: TextView? = null
    private var tabsRow: LinearLayout? = null
    private var footerRow: LinearLayout? = null
    private var textAreaContainer: LinearLayout? = null
    private var capturePreviewContainer: LinearLayout? = null
    private var capturePreviewView: CapturePreviewView? = null
    private var capturePreviewStatus: TextView? = null
    private var originalTitle: TextView? = null
    private val cropValueViews = mutableMapOf<OverlayCropEdge, TextView>()
    private var cropEditorDraft = OverlayCrop.DEFAULT
    private var previewBitmap: Bitmap? = null
    private var previewInFlight = false
    private var furiganaTab: TextView? = null
    private var translationTab: TextView? = null
    private var grammarTab: TextView? = null
    private var furiganaTabContent: LinearLayout? = null
    private var translationTabContent: LinearLayout? = null
    private var grammarTabContent: LinearLayout? = null
    private var translationView: TextView? = null
    private var sentenceNoteView: TextView? = null
    private var grammarPanelView: TextView? = null
    private var originalView: TextView? = null
    private var wordRow: LinearLayout? = null
    private var wordDetail: TextView? = null
    private var wordActionsRow: HorizontalScrollView? = null
    private var historyTitle: TextView? = null
    private var historyView: TextView? = null

    private var currentWords: List<Word> = emptyList()
    private var currentGrammar: List<GrammarPoint> = emptyList()
    private var currentSourceText: String = ""
    private var currentTranslation: String = ""
    private var selectedWord: Int? = null
    private var lastResultLandscape: Boolean? = null
    private var activePanelTab = PanelTab.TRANSLATION
    private var showFurigana = true
    private var showTranslation = true
    private var showGrammar = true
    private var panelDesiredVisible = false
    private var captureBusy = false
    private var pendingCapture: ((String?, String?) -> Unit)? = null

    @Volatile private var lastAutoInspectMs = 0L
    @Volatile private var autoRebaselineUntilMs = 0L
    private val autoLumaGate = AutoLumaGate()
    private val rebaselineSnapshotTask = Runnable { snapshotLatestAsBaseline() }

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) {
            if (displayId == Display.DEFAULT_DISPLAY) handleScreenLayoutChanged()
        }

        override fun onDisplayRemoved(displayId: Int) = Unit

        override fun onDisplayChanged(displayId: Int) {
            if (displayId == Display.DEFAULT_DISPLAY) handleScreenLayoutChanged()
        }
    }

    override fun onCreate() {
        super.onCreate()
        val savedLanguage = getSharedPreferences(PREFS, MODE_PRIVATE)
            .getString(PREF_LANGUAGE, null)
        if (savedLanguage != null) {
            appLanguage = normalizeOverlayLanguage(savedLanguage)
        }
        instance = this
        windowManager = getSystemService(WindowManager::class.java)
        displayManager = getSystemService(DisplayManager::class.java)
        workerThread = HandlerThread("vn-asyik-screen-translate").apply { start() }
        worker = Handler(workerThread.looper)
        displayManager.registerDisplayListener(displayListener, main)
        ending = false
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        handleScreenLayoutChanged()
    }

    private fun handleScreenLayoutChanged() {
        if (ending) return
        worker.post {
            if (ending || display == null) return@post
            val (sw, sh) = screenSize()
            val bounds = boundedCaptureSize(sw, sh)
            if (captureWidth != bounds.first || captureHeight != bounds.second) {
                resizeCapture(sw, sh)
                autoLumaGate.rebaseline()
                autoRebaselineUntilMs = SystemClock.uptimeMillis() + OVERLAY_SETTLE_DELAY_MS
                lastAutoInspectMs = 0L
            }
        }
        main.post {
            if (ending || !overlayInstalled) return@post
            val (sw, sh) = screenSize()
            fabContainer?.let { container ->
                fabParams?.let { fp ->
                    val maxX = max(0, sw - fp.width)
                    val maxY = max(0, sh - fp.height)
                    fp.x = fp.x.coerceIn(0, maxX)
                    fp.y = fp.y.coerceIn(0, maxY)
                    runCatching { windowManager.updateViewLayout(container, fp) }
                }
            }
            updatePanelLayoutSize(sw, sh)
            hideWordPopup()
            val isLandscape = sw > sh
            if (lastResultLandscape != null && lastResultLandscape != isLandscape) {
                clearWordHitViews()
                currentGrammar = emptyList()
                canvasView?.setData(emptyList(), null, false)
                showCaption(null)
            } else {
                rebuildWordHitViews()
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> {
                if (projection != null || ending) return START_NOT_STICKY
                try {
                    createChannel()
                    val notification = buildNotification()
                    if (Build.VERSION.SDK_INT >= 29) {
                        startForeground(
                            NOTIFICATION,
                            notification,
                            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
                        )
                    } else {
                        startForeground(NOTIFICATION, notification)
                    }
                    val consent = if (Build.VERSION.SDK_INT >= 33) {
                        intent.getParcelableExtra("consent", Intent::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra<Intent>("consent")
                    }
                    checkNotNull(consent) { "Missing projection consent" }
                    val resultCode = intent.getIntExtra("resultCode", 0)
                    worker.post { startProjection(resultCode, consent) }
                } catch (_: Exception) {
                    completeStart("failed")
                    beginShutdown("failed")
                }
            }
            ACTION_STOP -> beginShutdown("stopped")
            else -> return START_NOT_STICKY
        }
        return START_NOT_STICKY
    }

    private fun screenSize(): Pair<Int, Int> {
        return if (Build.VERSION.SDK_INT >= 30) {
            val bounds = windowManager.maximumWindowMetrics.bounds
            bounds.width() to bounds.height()
        } else {
            val metrics = android.util.DisplayMetrics()
            @Suppress("DEPRECATION")
            windowManager.defaultDisplay.getRealMetrics(metrics)
            metrics.widthPixels to metrics.heightPixels
        }
    }

    private fun startProjection(resultCode: Int, consent: Intent) {
        if (ending) return
        try {
            val manager = getSystemService(MediaProjectionManager::class.java)
            val mediaProjection = manager.getMediaProjection(resultCode, consent)
                ?: error("Projection unavailable")
            projection = mediaProjection
            mediaProjection.registerCallback(object : MediaProjection.Callback() {
                override fun onStop() {
                    main.post { beginShutdown("stopped") }
                }

                override fun onCapturedContentVisibilityChanged(isVisible: Boolean) {
                    worker.post {
                        contentVisible = isVisible
                        if (!isVisible) {
                            latest?.close()
                            latest = null
                        }
                    }
                }

                override fun onCapturedContentResize(width: Int, height: Int) {
                    worker.post {
                        if (!ending && width > 0 && height > 0) resizeCapture(width, height)
                    }
                }
            }, worker)
            val (screenWidth, screenHeight) = screenSize()
            val bounds = boundedCaptureSize(screenWidth, screenHeight)
            contentVisible = true
            captureWidth = bounds.first
            captureHeight = bounds.second
            reader = newReader(bounds.first, bounds.second)
            display = mediaProjection.createVirtualDisplay(
                "VN Asyik Screen Translate",
                bounds.first,
                bounds.second,
                resources.configuration.densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                reader!!.surface,
                null,
                worker
            )
            main.post {
                if (ending) return@post
                try {
                    installOverlay()
                    completeStart(null)
                } catch (_: Exception) {
                    completeStart("failed")
                    beginShutdown("failed")
                }
            }
        } catch (_: Exception) {
            main.post {
                completeStart("failed")
                beginShutdown("failed")
            }
        }
    }

    private fun newReader(width: Int, height: Int): ImageReader =
        ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 3).apply {
            setOnImageAvailableListener({ available ->
                if (available !== reader || ending) return@setOnImageAvailableListener
                val image = try {
                    available.acquireLatestImage()
                } catch (_: Exception) {
                    null
                }
                if (image != null && contentVisible) {
                    var keep = true
                    if (autoMode && !autoPaused && !busy && !captureBusy) {
                        keep = inspectAutoModeLuma(image)
                    }
                    if (keep) {
                        latest?.close()
                        latest = image
                    } else {
                        image.close()
                    }
                } else {
                    image?.close()
                }
            }, worker)
        }

    private fun resizeCapture(width: Int, height: Int) {
        val activeDisplay = display ?: return
        try {
            val bounds = boundedCaptureSize(width, height)
            val previous = reader
            latest?.close()
            latest = null
            captureWidth = bounds.first
            captureHeight = bounds.second
            val next = newReader(bounds.first, bounds.second)
            reader = next
            try {
                activeDisplay.surface = next.surface
                activeDisplay.resize(bounds.first, bounds.second, resources.configuration.densityDpi)
            } finally {
                previous?.close()
            }
        } catch (_: Exception) {
            main.post { beginShutdown("failed") }
        }
    }

    private fun requestCapture(callback: (String?, String?) -> Unit) {
        main.post {
            if (!running || ending) {
                callback(null, "not_running")
                return@post
            }
            if (captureBusy) {
                callback(null, "busy")
                return@post
            }
            captureBusy = true
            pendingCapture = callback
            val restorePanel = panelDesiredVisible
            hideWordPopup()
            for (hit in wordHitViews) hit.visibility = View.GONE
            fabContainer?.visibility = View.INVISIBLE
            panelView?.visibility = View.INVISIBLE
            paintLayer?.visibility = View.INVISIBLE
            val (sw, sh) = screenSize()
            val expected = boundedCaptureSize(sw, sh)
            worker.post {
                val resized = display != null && (captureWidth != expected.first || captureHeight != expected.second)
                if (resized) {
                    resizeCapture(sw, sh)
                }
                val waitLimit = if (resized) 450L else 240L
                worker.postDelayed({
                    waitAndEncodeFrame(SystemClock.uptimeMillis() + waitLimit) { dataUrl, error ->
                        main.post {
                            if (ending) {
                                pendingCapture?.invoke(null, "not_running")
                                pendingCapture = null
                                return@post
                            }
                            fabContainer?.visibility = View.VISIBLE
                            panelView?.visibility = if (restorePanel) View.VISIBLE else View.GONE
                            paintLayer?.visibility = View.VISIBLE
                            updateCaptionVisibility()
                            for (hit in wordHitViews) hit.visibility = View.VISIBLE
                            rebaselineAutoLuma()
                            captureBusy = false
                            val done = pendingCapture
                            pendingCapture = null
                            done?.invoke(dataUrl, error)
                        }
                    }
                }, CAPTURE_DELAY_MS)
            }
        }
    }

    private fun waitAndEncodeFrame(deadlineMs: Long, done: (String?, String?) -> Unit) {
        if (ending || latest != null || !contentVisible || SystemClock.uptimeMillis() >= deadlineMs) {
            captureAndEncode(done)
            return
        }
        worker.postDelayed({ waitAndEncodeFrame(deadlineMs, done) }, 30L)
    }

    private fun captureAndEncode(done: (String?, String?) -> Unit) {
        if (ending) {
            done(null, "not_running")
            return
        }
        if (!contentVisible) {
            done(null, "content_hidden")
            return
        }
        val image = latest
        if (image == null) {
            done(null, "no_frame")
            return
        }
        latest = null
        image.use {
            try {
                val plane = it.planes[0]
                val bytes = packedRgba(
                    plane.buffer,
                    it.width,
                    it.height,
                    plane.rowStride,
                    plane.pixelStride
                )
                val bitmap = Bitmap.createBitmap(it.width, it.height, Bitmap.Config.ARGB_8888)
                try {
                    bitmap.copyPixelsFromBuffer(bytes)
                    val encoded = ByteArrayOutputStream()
                    check(bitmap.compress(Bitmap.CompressFormat.JPEG, 95, encoded))
                    val bytes = encoded.toByteArray()
                    Log.i(TAG, "captured ${it.width}x${it.height} jpeg=${bytes.size}")
                    val dataUrl = "data:image/jpeg;base64," +
                        Base64.encodeToString(bytes, Base64.NO_WRAP)
                    done(dataUrl, null)
                } finally {
                    bitmap.recycle()
                }
            } catch (_: Exception) {
                Log.w(TAG, "capture encode failed")
                done(null, "encode_failed")
            }
        }
    }

    private fun beginShutdown(error: String?) {
        if (ending) return
        ending = true
        markStopped()
        val pending = pendingCapture
        pendingCapture = null
        captureBusy = false
        main.post {
            pending?.invoke(null, "not_running")
            removeOverlay()
            try {
                stopForeground(STOP_FOREGROUND_REMOVE)
            } catch (_: Exception) {
            }
            stopSelf()
        }
        worker.post {
            captureWidth = 0
            captureHeight = 0
            latest?.close()
            latest = null
            runCatching { display?.release() }
            display = null
            runCatching { reader?.close() }
            reader = null
            runCatching { projection?.stop() }
            projection = null
        }
    }

    override fun onDestroy() {
        if (!ending) {
            ending = true
            markStopped()
        }
        runCatching { displayManager.unregisterDisplayListener(displayListener) }
        removeOverlay()
        main.removeCallbacksAndMessages(null)
        worker.removeCallbacks(rebaselineSnapshotTask)
        worker.post {
            captureWidth = 0
            captureHeight = 0
            latest?.close()
            latest = null
            runCatching { display?.release() }
            display = null
            runCatching { reader?.close() }
            reader = null
            runCatching { projection?.stop() }
            projection = null
            workerThread.quitSafely()
        }
        if (instance === this) instance = null
        super.onDestroy()
    }

    // --- Overlay windows -------------------------------------------------

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).roundToInt()

    private fun roundedDrawable(
        color: Int,
        radius: Float,
        strokeWidth: Int = 0,
        strokeColor: Int = 0,
    ): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        cornerRadius = radius
        setColor(color)
        if (strokeWidth > 0) setStroke(strokeWidth, strokeColor)
    }

    private fun activeCrop(): OverlayCrop =
        normalizeOverlayCrop(OverlayCrop(cropLeft, cropTop, cropRight, cropBottom))

    private fun applyCropValue(crop: OverlayCrop) {
        val normalized = normalizeOverlayCrop(crop)
        cropLeft = normalized.left
        cropTop = normalized.top
        cropRight = normalized.right
        cropBottom = normalized.bottom
    }

    private fun makeSmallButton(
        label: String,
        primary: Boolean = false,
        onClick: () -> Unit,
    ): TextView = TextView(this).apply {
        text = label
        textSize = 10.5f
        maxLines = 1
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.END
        gravity = Gravity.CENTER
        includeFontPadding = false
        setTextColor(Color.WHITE)
        setPadding(dp(8), dp(4), dp(8), dp(4))
        background = if (primary) {
            roundedDrawable(
                Color.rgb(18, 110, 104),
                dp(8).toFloat(),
                dp(1),
                Color.argb(180, 130, 220, 212),
            )
        } else {
            roundedDrawable(
                Color.rgb(31, 46, 52),
                dp(8).toFloat(),
                dp(1),
                Color.argb(130, 110, 136, 142),
            )
        }
        setOnClickListener { onClick() }
    }

    override fun getResources(): Resources {
        val language = normalizeOverlayLanguage(appLanguage)
        val cached = localizedResources
        if (cached != null && localizedResourcesLanguage == language) return cached
        val config = Configuration(super.getResources().configuration).apply {
            setLocales(LocaleList.forLanguageTags(language))
        }
        val localized = createConfigurationContext(config).resources
        localizedResources = localized
        localizedResourcesLanguage = language
        return localized
    }

    private fun rebuildOverlayForLanguage() {
        if (ending || !overlayInstalled) return
        val wasPanelOpen = panelDesiredVisible
        val payload = lastResultPayload
        val errorCode = lastErrorCode
        val errorMessage = lastErrorMessage
        removeOverlay()
        installOverlay()
        when {
            payload != null -> renderResult(payload)
            errorCode != null -> renderErrorOnMain(errorCode, errorMessage)
            else -> applyOverlayVisibility()
        }
        if (wasPanelOpen) {
            main.post { if (!ending) showDetails(true) }
        }
        refreshNotification()
    }

    private fun refreshNotification() {
        if (!running || ending) return
        runCatching {
            getSystemService(NotificationManager::class.java)
                .notify(NOTIFICATION, buildNotification())
        }
    }

    private fun overlayType(): Int =
        if (Build.VERSION.SDK_INT >= 26) WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        else @Suppress("DEPRECATION") WindowManager.LayoutParams.TYPE_PHONE

    private fun applyFullScreenOverlayLayout(params: WindowManager.LayoutParams) {
        if (Build.VERSION.SDK_INT >= 28) {
            params.layoutInDisplayCutoutMode =
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                } else {
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                }
        }
        if (Build.VERSION.SDK_INT >= 30) {
            params.fitInsetsTypes = 0
        }
    }

    private fun installOverlay() {
        if (overlayInstalled) return
        val (screenWidth, screenHeight) = screenSize()
        installCanvas()
        installFab(screenWidth, screenHeight)
        installPanel(screenWidth)
        overlayInstalled = true
        applyOverlayVisibility()
    }

    private fun installCanvas() {
        val layer = FrameLayout(this)
        val view = TranslateOverlayView(this)
        layer.addView(view)
        val captionContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            setPadding(dp(10), dp(4), dp(10), dp(4))
            background = GradientDrawable().apply {
                cornerRadius = dp(6).toFloat()
                setColor(Color.rgb(14, 23, 25))
            }
        }
        val line = TextView(this).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            gravity = Gravity.CENTER
            textSize = 14f
            setTextColor(Color.WHITE)
        }
        captionContainer.addView(line)
        layer.addView(
            captionContainer,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL,
            ).apply { setMargins(dp(12), dp(20), dp(12), dp(14)) },
        )
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.MATCH_PARENT,
            overlayType(),
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = 0
            y = 0
            applyFullScreenOverlayLayout(this)
            // Android 12+ checks combined *window* opacity even on blank pixels.
            // Keep the caption and all ruby in the same non-touchable window.
            if (Build.VERSION.SDK_INT >= 31) {
                alpha = min(0.78f, getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch)
            }
        }
        windowManager.addView(layer, params)
        paintLayer = layer
        canvasView = view
        captionBox = captionContainer
        caption = line
    }

    private fun installFab(screenWidth: Int, screenHeight: Int) {
        val bubbleSize = dp(46)
        val toggleHeight = dp(24)
        val gap = dp(4)
        val containerWidth = bubbleSize
        val containerHeight = bubbleSize + gap + toggleHeight

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
        }
        val fab = TextView(this).apply {
            text = "訳"
            textSize = 21f
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            contentDescription = getString(R.string.screen_translate_button_desc)
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.rgb(15, 118, 110))
                setStroke(dp(1), Color.argb(170, 255, 255, 255))
            }
        }
        val autoToggle = TextView(this).apply {
            text = getString(R.string.screen_translate_auto_badge)
            textSize = 9.5f
            setTypeface(typeface, Typeface.BOLD)
            maxLines = 1
            isSingleLine = true
            gravity = Gravity.CENTER
            includeFontPadding = false
            contentDescription = getString(R.string.screen_translate_auto_toggle_desc)
        }
        container.addView(fab, LinearLayout.LayoutParams(bubbleSize, bubbleSize))
        container.addView(
            autoToggle,
            LinearLayout.LayoutParams(bubbleSize, toggleHeight).apply { topMargin = gap },
        )

        val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
        val maxX = max(0, screenWidth - containerWidth)
        val maxY = max(0, screenHeight - containerHeight)
        val params = WindowManager.LayoutParams(
            containerWidth,
            containerHeight,
            overlayType(),
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = prefs.getInt(PREF_X, maxX - dp(8)).coerceIn(0, maxX)
            y = prefs.getInt(PREF_Y, dp(36)).coerceIn(0, maxY)
        }
        var downX = 0f
        var downY = 0f
        var startX = 0
        var startY = 0
        var moved = false
        val slop = ViewConfiguration.get(this).scaledTouchSlop
        fun attachDragTouch(target: View, allowLongClick: Boolean) {
            target.setOnTouchListener { _, event ->
                when (event.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        downX = event.rawX
                        downY = event.rawY
                        startX = params.x
                        startY = params.y
                        moved = false
                        true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        val dx = event.rawX - downX
                        val dy = event.rawY - downY
                        if (!moved && (abs(dx) > slop || abs(dy) > slop)) moved = true
                        if (moved) {
                            val (sw, sh) = screenSize()
                            params.x = (startX + dx.toInt()).coerceIn(0, max(0, sw - containerWidth))
                            params.y = (startY + dy.toInt()).coerceIn(0, max(0, sh - containerHeight))
                            runCatching { windowManager.updateViewLayout(container, params) }
                        }
                        true
                    }
                    MotionEvent.ACTION_UP -> {
                        if (!moved) {
                            if (allowLongClick && event.eventTime - event.downTime >= ViewConfiguration.getLongPressTimeout()) {
                                target.performLongClick()
                            } else {
                                target.performClick()
                            }
                        } else {
                            getSharedPreferences(PREFS, MODE_PRIVATE).edit()
                                .putInt(PREF_X, params.x)
                                .putInt(PREF_Y, params.y)
                                .apply()
                            rebaselineAutoLuma()
                        }
                        true
                    }
                    MotionEvent.ACTION_CANCEL -> true
                    else -> false
                }
            }
        }
        fab.setOnClickListener { if (!busy) triggers.requestManual() }
        fab.setOnLongClickListener {
            if (!busy) showDetails(!panelDesiredVisible)
            true
        }
        autoToggle.setOnClickListener { toggleAutoModeFromBubble() }
        attachDragTouch(fab, allowLongClick = true)
        attachDragTouch(autoToggle, allowLongClick = false)
        windowManager.addView(container, params)
        fabContainer = container
        fabView = fab
        autoToggleView = autoToggle
        fabParams = params
        updateAutoToggleVisual()
        applyBusy(busy)
    }

    private fun isAutoActive(): Boolean = autoMode && !autoPaused

    private fun updateAutoToggleVisual() {
        val toggle = autoToggleView ?: return
        val active = isAutoActive()
        toggle.text = getString(R.string.screen_translate_auto_badge)
        toggle.background = if (active) {
            roundedDrawable(
                Color.rgb(15, 138, 126),
                dp(12).toFloat(),
                dp(1),
                Color.argb(220, 175, 248, 240),
            )
        } else {
            roundedDrawable(
                Color.argb(235, 22, 33, 38),
                dp(12).toFloat(),
                dp(1),
                Color.argb(145, 135, 160, 166),
            )
        }
        toggle.setTextColor(if (active) Color.WHITE else Color.rgb(172, 192, 196))
        toggle.contentDescription = getString(
            if (active) R.string.screen_translate_auto_on else R.string.screen_translate_auto_off,
        )
    }

    private fun toggleAutoModeFromBubble() {
        val nextEnabled = !isAutoActive()
        autoMode = nextEnabled
        autoPaused = false
        if (!nextEnabled) {
            triggers.clearAuto()
        } else {
            resetAutoLuma()
        }
        ScreenTranslateService.stageAutoModeUpdate(nextEnabled)
        updateAutoToggleVisual()
        Log.i(TAG, "bubble toggled auto=$nextEnabled")
        Toast.makeText(
            this,
            if (nextEnabled) R.string.screen_translate_auto_on else R.string.screen_translate_auto_off,
            Toast.LENGTH_SHORT,
        ).show()
    }

    private fun installPanel(screenWidth: Int) {
        val panel = CappedScrollView(this).apply {
            visibility = View.GONE
            isFillViewport = false
            clipToPadding = false
            background = roundedDrawable(
                Color.argb(248, 17, 26, 30),
                dp(14).toFloat(),
                dp(1),
                Color.argb(150, 95, 125, 132),
            )
        }
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(14), dp(16), dp(14))
        }
        panel.addView(
            content,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
            ),
        )

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(10))
        }
        val title = TextView(this).apply {
            text = getString(R.string.screen_translate_title)
            setTextColor(Color.WHITE)
            textSize = 15.5f
            setTypeface(typeface, Typeface.BOLD)
            includeFontPadding = false
        }
        header.addView(title, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val close = TextView(this).apply {
            text = "×"
            contentDescription = getString(R.string.screen_translate_close)
            setTextColor(Color.rgb(210, 224, 227))
            textSize = 18f
            gravity = Gravity.CENTER
            includeFontPadding = false
            background = roundedDrawable(Color.argb(255, 29, 42, 48), dp(20).toFloat())
            setOnClickListener {
                showDetails(false)
            }
        }
        header.addView(close, LinearLayout.LayoutParams(dp(40), dp(40)))
        content.addView(header)
        panelTitle = title

        val tabs = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        val makeTabButton = { label: String, onSelect: () -> Unit ->
            TextView(this).apply {
                text = label
                textSize = 12f
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                gravity = Gravity.CENTER
                includeFontPadding = false
                setPadding(dp(8), 0, dp(8), 0)
                setOnClickListener { onSelect() }
            }
        }
        val furigana = makeTabButton(getString(R.string.screen_translate_furigana)) {
            activePanelTab = PanelTab.FURIGANA
            applyPanelTab()
        }
        val translationChip = makeTabButton(getString(R.string.screen_translate_translation)) {
            activePanelTab = PanelTab.TRANSLATION
            applyPanelTab()
        }
        val grammarChip = makeTabButton(getString(R.string.screen_translate_grammar)) {
            activePanelTab = PanelTab.GRAMMAR
            applyPanelTab()
        }
        tabs.addView(
            furigana,
            LinearLayout.LayoutParams(0, dp(34), 1f).apply { marginEnd = dp(5) },
        )
        tabs.addView(
            translationChip,
            LinearLayout.LayoutParams(0, dp(34), 1f).apply { marginEnd = dp(5) },
        )
        tabs.addView(
            grammarChip,
            LinearLayout.LayoutParams(0, dp(34), 1f),
        )
        content.addView(tabs)
        tabsRow = tabs
        furiganaTab = furigana
        translationTab = translationChip
        grammarTab = grammarChip

        val meta = TextView(this).apply {
            setTextColor(Color.rgb(152, 174, 178))
            textSize = 10.5f
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            includeFontPadding = false
            setLineSpacing(dp(1).toFloat(), 1f)
        }
        content.addView(
            meta,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply {
                topMargin = dp(8)
                bottomMargin = dp(8)
            },
        )
        panelMeta = meta

        val furiganaContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val wordScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            clipToPadding = false
            setPadding(0, dp(2), 0, dp(2))
        }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        wordScroll.addView(row)
        furiganaContainer.addView(wordScroll)
        wordRow = row

        val detailCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), dp(8), dp(10), dp(8))
            background = roundedDrawable(Color.argb(255, 24, 37, 43), dp(8).toFloat())
        }
        val detail = TextView(this).apply {
            text = getString(R.string.screen_translate_word_hint)
            setTextColor(Color.rgb(170, 190, 194))
            textSize = 12.5f
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
        }
        detailCard.addView(detail)
        furiganaContainer.addView(
            detailCard,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(8) },
        )
        wordDetail = detail

        val actionBarScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
            setPadding(0, dp(4), 0, 0)
        }
        val actionBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, 0)
        }
        val btnWord = makeActionButton(getString(R.string.screen_translate_speak_word)) {
            val word = selectedWord?.let { currentWords.getOrNull(it) } ?: return@makeActionButton
            speakWithFeedback(word.reading.ifEmpty { word.surface })
        }
        val btnSentence = makeActionButton(getString(R.string.screen_translate_speak_sentence)) {
            if (currentSourceText.isBlank()) return@makeActionButton
            speakWithFeedback(currentSourceText)
        }
        val btnAnki = makeActionButton(getString(R.string.screen_translate_add_anki)) {
            val word = selectedWord?.let { currentWords.getOrNull(it) } ?: return@makeActionButton
            exportWordToAnki(word)
        }
        actionBar.addView(btnWord)
        actionBar.addView(btnSentence)
        actionBar.addView(btnAnki)
        actionBarScroll.addView(actionBar)
        furiganaContainer.addView(actionBarScroll)
        wordActionsRow = actionBarScroll
        content.addView(furiganaContainer)
        furiganaTabContent = furiganaContainer

        val translationContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.VISIBLE
        }
        val translation = TextView(this).apply {
            setTextColor(Color.WHITE)
            textSize = 15.5f
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
        }
        translationContainer.addView(translation)
        translationView = translation

        val sentenceNote = TextView(this).apply {
            setTextColor(Color.rgb(182, 202, 205))
            textSize = 12f
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
            setPadding(0, dp(6), 0, 0)
            visibility = View.GONE
        }
        translationContainer.addView(sentenceNote)
        sentenceNoteView = sentenceNote

        val originalLabel = TextView(this).apply {
            text = getString(R.string.screen_translate_recognized_text)
            setTextColor(Color.rgb(142, 166, 170))
            textSize = 10.5f
            includeFontPadding = false
            visibility = View.GONE
        }
        translationContainer.addView(
            originalLabel,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(10) },
        )
        originalTitle = originalLabel
        val original = TextView(this).apply {
            setTextColor(Color.rgb(168, 188, 192))
            textSize = 11.5f
            maxLines = 5
            ellipsize = TextUtils.TruncateAt.END
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
            visibility = View.GONE
        }
        translationContainer.addView(
            original,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(3) },
        )
        originalView = original

        val histTitle = TextView(this).apply {
            text = getString(R.string.screen_translate_history)
            setTextColor(Color.rgb(142, 166, 170))
            textSize = 10.5f
            includeFontPadding = false
            visibility = View.GONE
        }
        translationContainer.addView(
            histTitle,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(12) },
        )
        historyTitle = histTitle
        val hist = TextView(this).apply {
            setTextColor(Color.rgb(188, 204, 208))
            textSize = 11.5f
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
            visibility = View.GONE
        }
        translationContainer.addView(
            hist,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(4) },
        )
        historyView = hist
        content.addView(translationContainer)
        translationTabContent = translationContainer

        val grammarContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val grammarView = TextView(this).apply {
            text = getString(R.string.screen_translate_grammar_empty)
            setTextColor(Color.rgb(214, 230, 232))
            textSize = 12.5f
            setLineSpacing(0f, 1.25f)
            includeFontPadding = false
        }
        grammarContainer.addView(
            grammarView,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(4) },
        )
        grammarPanelView = grammarView
        content.addView(grammarContainer)
        grammarTabContent = grammarContainer

        textAreaContainer = buildTextAreaContainer()
        content.addView(
            textAreaContainer,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(12) },
        )
        capturePreviewContainer = buildCapturePreviewContainer()
        content.addView(
            capturePreviewContainer,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(12) },
        )

        val divider = View(this).apply { setBackgroundColor(Color.argb(80, 120, 146, 152)) }
        content.addView(
            divider,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(1),
            ).apply {
                topMargin = dp(12)
                bottomMargin = dp(10)
            },
        )
        val footer = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val readButton = makeSmallButton(
            getString(R.string.screen_translate_capture),
            primary = true,
        ) { triggerAnalysisFromPanel() }
        val testButton = makeSmallButton(getString(R.string.screen_translate_test_capture)) {
            openCapturePreview()
        }
        val cropButton = makeSmallButton(getString(R.string.screen_translate_text_area)) {
            openCropEditor()
        }
        footer.addView(
            readButton,
            LinearLayout.LayoutParams(0, dp(34), 1f).apply { marginEnd = dp(5) },
        )
        footer.addView(
            testButton,
            LinearLayout.LayoutParams(0, dp(34), 1f).apply { marginEnd = dp(5) },
        )
        footer.addView(cropButton, LinearLayout.LayoutParams(0, dp(34), 1f))
        content.addView(footer)
        footerRow = footer

        val (_, screenHeight) = screenSize()
        val maxPanelHeight = min(dp(400), max(dp(200), (screenHeight * 0.78f).roundToInt()))
        val params = WindowManager.LayoutParams(
            min(dp(360), max(dp(240), screenWidth - dp(24))),
            WindowManager.LayoutParams.WRAP_CONTENT,
            overlayType(),
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            x = 0
            y = dp(16)
        }
        panel.maxHeight = maxPanelHeight
        windowManager.addView(panel, params)
        panelView = panel
        panelParams = params
        panelDesiredVisible = false
        panelMode = PanelMode.NORMAL
        applyPanelMode()
    }

    private fun updatePanelLayoutSize(screenWidth: Int, screenHeight: Int) {
        val panel = panelView ?: return
        val params = panelParams ?: return
        val nextW = min(dp(360), max(dp(240), screenWidth - dp(24)))
        val nextMaxH = min(dp(400), max(dp(200), (screenHeight * 0.78f).roundToInt()))
        var changed = false
        if (params.width != nextW) {
            params.width = nextW
            changed = true
        }
        if (panel is CappedScrollView && panel.maxHeight != nextMaxH) {
            panel.maxHeight = nextMaxH
            panel.requestLayout()
        }
        if (changed) {
            params.height = WindowManager.LayoutParams.WRAP_CONTENT
            params.y = dp(16)
            runCatching { windowManager.updateViewLayout(panel, params) }
        }
    }

    private fun buildTextAreaContainer(): LinearLayout {
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val hint = TextView(this).apply {
            text = getString(R.string.screen_translate_text_area_hint)
            setTextColor(Color.rgb(170, 190, 194))
            textSize = 11.5f
            setLineSpacing(0f, 1.15f)
            includeFontPadding = false
        }
        container.addView(hint)

        fun fieldCell(label: String, edge: OverlayCropEdge): LinearLayout {
            val cell = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
            }
            cell.addView(TextView(this).apply {
                text = label
                textSize = 10.5f
                setTextColor(Color.rgb(146, 168, 172))
                includeFontPadding = false
            })
            val controls = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            val minus = makeSmallButton("−") { adjustCropDraft(edge, -1) }
            val value = TextView(this).apply {
                textSize = 12f
                setTextColor(Color.WHITE)
                gravity = Gravity.CENTER
                includeFontPadding = false
            }
            val plus = makeSmallButton("+") { adjustCropDraft(edge, 1) }
            controls.addView(minus, LinearLayout.LayoutParams(dp(36), dp(32)))
            controls.addView(value, LinearLayout.LayoutParams(0, dp(32), 1f))
            controls.addView(plus, LinearLayout.LayoutParams(dp(36), dp(32)))
            cell.addView(
                controls,
                LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply { topMargin = dp(4) },
            )
            cropValueViews[edge] = value
            return cell
        }

        fun fieldRow(
            firstLabel: String,
            firstEdge: OverlayCropEdge,
            secondLabel: String,
            secondEdge: OverlayCropEdge,
        ): LinearLayout {
            val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            row.addView(
                fieldCell(firstLabel, firstEdge),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
                    .apply { marginEnd = dp(12) },
            )
            row.addView(
                fieldCell(secondLabel, secondEdge),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
            )
            return row
        }

        container.addView(
            fieldRow(
                getString(R.string.screen_translate_crop_left),
                OverlayCropEdge.LEFT,
                getString(R.string.screen_translate_crop_right),
                OverlayCropEdge.RIGHT,
            ),
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(10) },
        )
        container.addView(
            fieldRow(
                getString(R.string.screen_translate_crop_top),
                OverlayCropEdge.TOP,
                getString(R.string.screen_translate_crop_bottom),
                OverlayCropEdge.BOTTOM,
            ),
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(10) },
        )
        val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val cancel = makeSmallButton(getString(R.string.screen_translate_crop_cancel)) {
            setPanelMode(PanelMode.NORMAL)
        }
        val save = makeSmallButton(getString(R.string.screen_translate_crop_save), primary = true) {
            saveCropEditor()
        }
        actions.addView(
            cancel,
            LinearLayout.LayoutParams(0, dp(36), 1f).apply { marginEnd = dp(6) },
        )
        actions.addView(save, LinearLayout.LayoutParams(0, dp(36), 1f))
        container.addView(
            actions,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(14) },
        )
        return container
    }

    private fun buildCapturePreviewContainer(): LinearLayout {
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val status = TextView(this).apply {
            setTextColor(Color.rgb(170, 190, 194))
            textSize = 11.5f
            includeFontPadding = false
        }
        capturePreviewStatus = status
        container.addView(status)
        val preview = CapturePreviewView(this).apply { visibility = View.GONE }
        capturePreviewView = preview
        container.addView(
            preview,
            LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(168)).apply {
                topMargin = dp(8)
            },
        )
        val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val retry = makeSmallButton(getString(R.string.screen_translate_preview_retry)) {
            startCapturePreview()
        }
        val back = makeSmallButton(getString(R.string.screen_translate_crop_cancel)) {
            setPanelMode(PanelMode.NORMAL)
        }
        actions.addView(
            retry,
            LinearLayout.LayoutParams(0, dp(36), 1f).apply { marginEnd = dp(6) },
        )
        actions.addView(back, LinearLayout.LayoutParams(0, dp(36), 1f))
        container.addView(
            actions,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(12) },
        )
        return container
    }

    private fun setPanelMode(mode: PanelMode) {
        if (mode != PanelMode.CAPTURE_PREVIEW) releasePreviewBitmap()
        panelMode = mode
        applyPanelMode()
    }

    private fun applyPanelMode() {
        val mode = panelMode
        val normal = mode == PanelMode.NORMAL
        tabsRow?.visibility = if (normal) View.VISIBLE else View.GONE
        panelMeta?.visibility = if (normal) View.VISIBLE else View.GONE
        footerRow?.visibility = if (normal) View.VISIBLE else View.GONE
        textAreaContainer?.visibility = if (mode == PanelMode.TEXT_AREA) View.VISIBLE else View.GONE
        capturePreviewContainer?.visibility =
            if (mode == PanelMode.CAPTURE_PREVIEW) View.VISIBLE else View.GONE
        panelTitle?.text = when (mode) {
            PanelMode.NORMAL -> getString(R.string.screen_translate_title)
            PanelMode.TEXT_AREA -> getString(R.string.screen_translate_text_area)
            PanelMode.CAPTURE_PREVIEW -> getString(R.string.screen_translate_preview_title)
        }
        if (normal) {
            applyPanelTab()
        } else {
            furiganaTabContent?.visibility = View.GONE
            translationTabContent?.visibility = View.GONE
            grammarTabContent?.visibility = View.GONE
        }
        when (mode) {
            PanelMode.TEXT_AREA -> {
                updateCropEditorLabels()
                canvasView?.setCropGuide(cropEditorDraft)
            }
            PanelMode.CAPTURE_PREVIEW -> {
                canvasView?.setCropGuide(null)
                capturePreviewView?.setCrop(activeCrop())
            }
            PanelMode.NORMAL -> canvasView?.setCropGuide(null)
        }
    }

    private fun updateCropEditorLabels() {
        for ((edge, view) in cropValueViews) {
            val value = when (edge) {
                OverlayCropEdge.LEFT -> cropEditorDraft.left
                OverlayCropEdge.TOP -> cropEditorDraft.top
                OverlayCropEdge.RIGHT -> cropEditorDraft.right
                OverlayCropEdge.BOTTOM -> cropEditorDraft.bottom
            }
            view.text = "${kotlin.math.round(value * 100f).toInt()}%"
        }
    }

    private fun openCropEditor() {
        if (busy) return
        cropEditorDraft = activeCrop()
        panelMode = PanelMode.TEXT_AREA
        applyPanelMode()
    }

    private fun adjustCropDraft(edge: OverlayCropEdge, delta: Int) {
        cropEditorDraft = adjustOverlayCrop(cropEditorDraft, edge, delta)
        updateCropEditorLabels()
        canvasView?.setCropGuide(cropEditorDraft)
    }

    private fun saveCropEditor() {
        val gameId = currentGameId
        if (gameId.isNullOrBlank()) {
            Toast.makeText(this, R.string.screen_translate_crop_no_game, Toast.LENGTH_SHORT).show()
            return
        }
        val crop = normalizeOverlayCrop(cropEditorDraft)
        cropEditorDraft = crop
        applyCropValue(crop)
        ScreenTranslateService.stageCropUpdate(PendingCropUpdate(gameId, crop))
        Toast.makeText(this, R.string.screen_translate_crop_saved, Toast.LENGTH_SHORT).show()
        setPanelMode(PanelMode.NORMAL)
    }

    private fun triggerAnalysisFromPanel() {
        if (busy) return
        triggers.requestManual()
        showDetails(false)
    }

    private fun openCapturePreview() {
        if (busy) return
        releasePreviewBitmap()
        panelMode = PanelMode.CAPTURE_PREVIEW
        capturePreviewStatus?.text = getString(R.string.screen_translate_preview_capturing)
        capturePreviewView?.visibility = View.GONE
        applyPanelMode()
        startCapturePreview()
    }

    private fun startCapturePreview() {
        if (previewInFlight || captureBusy || busy) return
        previewInFlight = true
        releasePreviewBitmap()
        capturePreviewStatus?.text = getString(R.string.screen_translate_preview_capturing)
        capturePreviewView?.visibility = View.GONE
        requestCapture { dataUrl, error ->
            previewInFlight = false
            if (panelMode != PanelMode.CAPTURE_PREVIEW) return@requestCapture
            if (dataUrl == null) {
                val code = when (error) {
                    "timeout" -> "screen_translate_capture_timeout"
                    "content_hidden" -> "screen_translate_capture_unavailable"
                    else -> "screen_translate_capture_unavailable"
                }
                capturePreviewStatus?.text =
                    errorText(code, getString(R.string.screen_translate_preview_failed))
                capturePreviewView?.visibility = View.GONE
                return@requestCapture
            }
            val bitmap = try {
                val encoded = dataUrl.substringAfter(',', "")
                val bytes = Base64.decode(encoded, Base64.DEFAULT)
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            } catch (_: Exception) {
                null
            }
            if (bitmap == null) {
                capturePreviewStatus?.text = getString(R.string.screen_translate_preview_failed)
                capturePreviewView?.visibility = View.GONE
                return@requestCapture
            }
            releasePreviewBitmap()
            previewBitmap = bitmap
            capturePreviewView?.setCrop(activeCrop())
            capturePreviewView?.setBitmap(bitmap)
            capturePreviewView?.visibility = View.VISIBLE
            capturePreviewStatus?.text = getString(
                R.string.screen_translate_preview_meta,
                bitmap.width,
                bitmap.height,
            )
        }
    }

    private fun releasePreviewBitmap() {
        capturePreviewView?.setBitmap(null)
        previewBitmap?.recycle()
        previewBitmap = null
    }

    private fun removeOverlay() {
        overlayInstalled = false
        releasePreviewBitmap()
        previewInFlight = false
        clearWordHitViews()
        hideWordPopup()
        runCatching { fabContainer?.let { windowManager.removeView(it) } }
        runCatching { panelView?.let { windowManager.removeView(it) } }
        runCatching { paintLayer?.let { windowManager.removeView(it) } }
        fabContainer = null
        fabView = null
        autoToggleView = null
        panelView = null
        canvasView = null
        fabParams = null
        panelParams = null
        paintLayer = null
        captionBox = null
        caption = null
        furiganaTab = null
        translationTab = null
        grammarTab = null
        furiganaTabContent = null
        translationTabContent = null
        grammarTabContent = null
        panelMode = PanelMode.NORMAL
        panelTitle = null
        panelMeta = null
        tabsRow = null
        footerRow = null
        textAreaContainer = null
        capturePreviewContainer = null
        capturePreviewView = null
        capturePreviewStatus = null
        originalTitle = null
        originalView = null
        cropValueViews.clear()
    }

    private fun applyOverlayVisibility() {
        fabContainer?.visibility = View.VISIBLE
        paintLayer?.visibility = View.VISIBLE
        panelView?.visibility = if (panelDesiredVisible) View.VISIBLE else View.GONE
        updateCaptionVisibility()
    }

    private fun showDetails(visible: Boolean) {
        panelDesiredVisible = visible
        if (visible) {
            hideWordPopup()
            clearWordHitViews()
            panelMode = PanelMode.NORMAL
            releasePreviewBitmap()
            val (sw, sh) = screenSize()
            updatePanelLayoutSize(sw, sh)
        }
        panelView?.visibility = if (visible) View.VISIBLE else View.GONE
        if (!visible) {
            panelMode = PanelMode.NORMAL
            releasePreviewBitmap()
            selectedWord = null
            updateWordChipStyles()
            wordActionsRow?.visibility = View.GONE
            canvasView?.setData(currentWords, null, showFurigana)
            rebuildWordHitViews()
        }
        applyPanelMode()
        updateCaptionVisibility()
        // The panel itself lives on the captured display; treat our own UI
        // change as the new baseline instead of a game text change.
        rebaselineAutoLuma()
    }

    private fun updateCaptionVisibility() {
        val box = captionBox ?: return
        val line = caption ?: return
        val bottomOccupied = currentWords.any { word ->
            word.bbox?.let { it.y + it.height > 0.92f } == true
        }
        val useTop = when (translationPosition) {
            "top" -> true
            "bottom" -> false
            "nearDialog" -> currentWords.mapNotNull { it.bbox }.maxOfOrNull { it.y + it.height }?.let { it > 0.78f } ?: false
            else -> bottomOccupied
        }
        val params = box.layoutParams as FrameLayout.LayoutParams
        params.gravity = Gravity.CENTER_HORIZONTAL or (if (useTop) Gravity.TOP else Gravity.BOTTOM)
        box.layoutParams = params
        val visible = shouldShowCaptionBar(
            captionText = currentCaptionText?.toString(),
            isError = captionIsError,
            showTranslation = showTranslation,
            panelOpen = panelDesiredVisible,
            wordPopupOpen = wordPopupView != null,
            busy = busy,
        )
        line.text = currentCaptionText
        line.visibility = if (visible) View.VISIBLE else View.GONE
        box.visibility = if (visible) View.VISIBLE else View.GONE
    }

    private fun showCaption(text: CharSequence?, isError: Boolean = false) {
        currentCaptionText = text
        captionIsError = isError
        updateCaptionVisibility()
    }

    private fun applyBusy(value: Boolean) {
        main.post {
            val fab = fabView ?: return@post
            fab.alpha = if (value) 0.5f else 1f
            fab.text = if (value) "…" else "訳"
            if (value) {
                lastResultPayload = null
                lastErrorCode = null
                lastErrorMessage = ""
                currentWords = emptyList()
                currentGrammar = emptyList()
                currentSourceText = ""
                currentTranslation = ""
                selectedWord = null
                hideWordPopup()
                clearWordHitViews()
                showDetails(false)
                showCaption(null)
                panelTitle?.text = getString(R.string.screen_translate_title)
                panelMeta?.text = ""
                translationView?.setTextColor(Color.WHITE)
                translationView?.text = getString(R.string.screen_translate_reading)
                sentenceNoteView?.visibility = View.GONE
                grammarPanelView?.text = getString(R.string.screen_translate_grammar_empty)
                originalTitle?.visibility = View.GONE
                originalView?.text = ""
                originalView?.visibility = View.GONE
                wordRow?.removeAllViews()
                wordDetail?.text = ""
                wordDetail?.setTextColor(Color.rgb(170, 190, 194))
                wordActionsRow?.visibility = View.GONE
                historyTitle?.visibility = View.GONE
                historyView?.visibility = View.GONE
                canvasView?.setData(emptyList(), null, false)
                applyPanelTab()
            } else {
                updateCaptionVisibility()
            }
        }
    }

    private fun applyPanelTab() {
        activePanelTab = resolveActivePanelTab(activePanelTab, showGrammar)
        grammarTab?.visibility = if (showGrammar) View.VISIBLE else View.GONE
        styleTab(furiganaTab, activePanelTab == PanelTab.FURIGANA)
        styleTab(translationTab, activePanelTab == PanelTab.TRANSLATION)
        styleTab(grammarTab, activePanelTab == PanelTab.GRAMMAR)
        val normal = panelMode == PanelMode.NORMAL
        furiganaTabContent?.visibility =
            if (normal && activePanelTab == PanelTab.FURIGANA) View.VISIBLE else View.GONE
        translationTabContent?.visibility =
            if (normal && activePanelTab == PanelTab.TRANSLATION) View.VISIBLE else View.GONE
        grammarTabContent?.visibility =
            if (normal && activePanelTab == PanelTab.GRAMMAR) View.VISIBLE else View.GONE
    }

    private fun styleTab(view: TextView?, selected: Boolean) {
        if (view == null) return
        view.background = if (selected) {
            roundedDrawable(
                Color.rgb(19, 105, 99),
                dp(8).toFloat(),
                dp(1),
                Color.argb(170, 130, 220, 212),
            )
        } else {
            roundedDrawable(
                Color.rgb(27, 41, 47),
                dp(8).toFloat(),
                dp(1),
                Color.argb(90, 110, 136, 142),
            )
        }
        view.setTextColor(if (selected) Color.WHITE else Color.rgb(172, 192, 196))
    }

    private fun formatGrammarText(limit: Int): String {
        if (currentGrammar.isEmpty()) return ""
        return currentGrammar
            .take(limit)
            .joinToString("\n\n") { "• ${it.pattern}\n  ${it.explanation}" }
    }

    private fun applyContentVisibility() {
        val fullGrammar = if (showGrammar) formatGrammarText(8) else ""
        grammarPanelView?.text = if (fullGrammar.isNotEmpty()) {
            fullGrammar
        } else {
            getString(R.string.screen_translate_grammar_empty)
        }
        applyPanelTab()
        updateCaptionVisibility()
        canvasView?.setData(currentWords, selectedWord, showFurigana)
    }

    private fun readBox(json: JSONObject?): NormRect? = json?.let {
        NormRect(it.optDouble("x", 0.0).toFloat(), it.optDouble("y", 0.0).toFloat(),
            it.optDouble("width", 0.0).toFloat(), it.optDouble("height", 0.0).toFloat())
    }

    private fun renderResult(payloadJson: String) {
        main.post {
            lastResultPayload = payloadJson
            lastErrorCode = null
            lastErrorMessage = ""
            try {
                val payload = JSONObject(payloadJson)
                val result = payload.getJSONObject("result")
                payload.optJSONObject("crop")?.let { crop ->
                    applyCropValue(
                        OverlayCrop(
                            crop.optDouble("left", 0.05).toFloat(),
                            crop.optDouble("top", 0.58).toFloat(),
                            crop.optDouble("right", 0.95).toFloat(),
                            crop.optDouble("bottom", 0.94).toFloat(),
                        ),
                    )
                }
                if (payload.has("gameId") && !payload.isNull("gameId")) {
                    payload.optString("gameId", "").trim().ifEmpty { null }?.let { id ->
                        currentGameId = id
                    }
                }
                if (payload.has("gameTitle") && !payload.isNull("gameTitle")) {
                    payload.optString("gameTitle", "").trim().ifEmpty { null }?.let { gameTitle ->
                        currentGameTitle = gameTitle
                    }
                }
                showFurigana = payload.optBoolean("showFurigana", true)
                showTranslation = payload.optBoolean("showTranslation", true)
                showGrammar = payload.optBoolean("showGrammar", showGrammarDefault)
                furiganaMode = payload.optString("furiganaMode", furiganaMode)
                translationPosition = payload.optString("translationPosition", translationPosition)

                val grammarList = mutableListOf<GrammarPoint>()
                val grammarArray = result.optJSONArray("grammar")
                if (grammarArray != null) {
                    for (index in 0 until grammarArray.length()) {
                        val item = grammarArray.optJSONObject(index) ?: continue
                        val pattern = item.optString("pattern", "").trim()
                        val explanation = item.optString("explanation", "").trim()
                        if (pattern.isNotEmpty() && explanation.isNotEmpty()) {
                            grammarList.add(GrammarPoint(pattern, explanation))
                        }
                    }
                }
                currentGrammar = grammarList

                val words = mutableListOf<Word>()
                val wordsArray = result.optJSONArray("words")
                if (wordsArray != null) {
                    for (index in 0 until wordsArray.length()) {
                        val item = wordsArray.optJSONObject(index) ?: continue
                        val surface = item.optString("surface", "").trim()
                        if (surface.isEmpty()) continue
                        val ruby = item.optJSONObject("ruby")
                        words.add(
                            Word(
                                surface,
                                item.optString("reading", "").trim(),
                                item.optString("romaji", "").trim(),
                                item.optString("pitch", "").trim(),
                                item.optString("meaning", "").trim(),
                                item.optString("explanation", "").trim(),
                                item.optString("dictionary", "").trim(),
                                readBox(item.optJSONObject("bbox")),
                                ruby?.optString("text").orEmpty(),
                                ruby?.optString("romaji").orEmpty(),
                                readBox(ruby?.optJSONObject("bbox")),
                            )
                        )
                    }
                }
                currentWords = words
                val (sw, sh) = screenSize()
                lastResultLandscape = sw > sh
                selectedWord = null
                wordActionsRow?.visibility = View.GONE
                hideWordPopup()

                val offlineOnly = result.optBoolean("offlineOnly", false)
                val rawTranslation = result.optString("translation", "")
                val translation = if (rawTranslation.isNotBlank()) {
                    rawTranslation
                } else if (offlineOnly) {
                    getString(R.string.screen_translate_offline_banner)
                } else {
                    ""
                }
                val sentenceNote = result.optString("sentenceNote", "").trim()
                val sourceText = result.optString("sourceText", "")
                currentSourceText = sourceText
                currentTranslation = rawTranslation
                translationView?.setTextColor(Color.WHITE)
                translationView?.text = if (translation.isNotEmpty()) {
                    translation
                } else {
                    getString(R.string.screen_translate_no_translation)
                }
                sentenceNoteView?.text = sentenceNote
                sentenceNoteView?.visibility = if (sentenceNote.isNotEmpty()) View.VISIBLE else View.GONE
                val hasSource = sourceText.isNotBlank()
                originalTitle?.visibility = if (hasSource) View.VISIBLE else View.GONE
                originalView?.text = sourceText
                originalView?.visibility = if (hasSource) View.VISIBLE else View.GONE
                wordDetail?.text = if (words.isEmpty()) {
                    getString(R.string.screen_translate_no_words)
                } else {
                    getString(R.string.screen_translate_word_hint)
                }
                wordDetail?.setTextColor(Color.rgb(170, 190, 194))
                buildWordChips(words)

                val metaParts = mutableListOf<String>()
                metaParts.add("OCR ${result.optLong("ocrMs", 0)} ms")
                metaParts.add("AI ${result.optLong("analysisMs", 0)} ms")
                val requestUsage = result.optJSONObject("usage")
                val sessionUsage = payload.optJSONObject("usage")
                if (sessionUsage != null && sessionUsage.optBoolean("reported", false)) {
                    val requestTokens = requestUsage?.optLong("totalTokens", 0) ?: 0
                    val sessionTokens = sessionUsage.optLong("totalTokens", 0)
                    metaParts.add(
                        getString(R.string.screen_translate_tokens, requestTokens, sessionTokens)
                    )
                }
                panelMeta?.text = metaParts.joinToString(" · ")
                buildHistory(payload, result.optString("id", ""))
                showDetails(false)
                showCaption(translation, isError = false)
                paintLayer?.visibility = View.VISIBLE
                applyContentVisibility()
                fabContainer?.visibility = View.VISIBLE
                Log.i(
                    TAG,
                    "result shown source=${sourceText.length} translation=${translation.length} offline=$offlineOnly",
                )
                // Our own result overlay changes the captured pixels. Make it
                // the new settled baseline so Auto Mode does not immediately
                // capture the same screen again just to discard a duplicate.
                rebaselineAutoLuma()
            } catch (_: Exception) {
                renderErrorOnMain("screen_translate_error_internal", "")
            }
        }
    }

    private fun styleWordChip(chip: TextView, active: Boolean) {
        chip.background = if (active) {
            roundedDrawable(
                Color.rgb(19, 105, 99),
                dp(8).toFloat(),
                dp(1),
                Color.argb(190, 150, 225, 218),
            )
        } else {
            roundedDrawable(
                Color.rgb(28, 43, 49),
                dp(8).toFloat(),
                dp(1),
                Color.argb(120, 105, 132, 138),
            )
        }
    }

    private fun updateWordChipStyles() {
        val row = wordRow ?: return
        for (i in 0 until row.childCount) {
            val chip = row.getChildAt(i) as? TextView ?: continue
            val active = (chip.tag as? Int) == selectedWord
            styleWordChip(chip, active)
        }
    }

    private fun buildWordChips(words: List<Word>) {
        val row = wordRow ?: return
        row.removeAllViews()
        var lastKey: Pair<String, String>? = null
        for ((index, word) in words.withIndex()) {
            val key = word.surface to word.reading
            if (key == lastKey) continue
            lastKey = key
            val builder = SpannableStringBuilder(word.surface)
            if (word.reading.isNotEmpty() && word.reading != word.surface) {
                builder.append("\n")
                val start = builder.length
                builder.append(word.reading)
                val readingSize = android.util.TypedValue.applyDimension(
                    android.util.TypedValue.COMPLEX_UNIT_SP,
                    9.5f,
                    resources.displayMetrics,
                ).toInt().coerceAtLeast(dp(9))
                builder.setSpan(
                    AbsoluteSizeSpan(readingSize, false),
                    start,
                    builder.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
                builder.setSpan(
                    ForegroundColorSpan(Color.rgb(170, 194, 198)),
                    start,
                    builder.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            }
            val chip = TextView(this).apply {
                tag = index
                text = builder
                minWidth = dp(48)
                minHeight = dp(46)
                textSize = 12.5f
                gravity = Gravity.CENTER
                maxLines = 2
                includeFontPadding = false
                setTextColor(Color.WHITE)
                setLineSpacing(dp(1).toFloat(), 1f)
                setPadding(dp(10), dp(6), dp(10), dp(6))
                setOnClickListener { selectWord(index) }
            }
            styleWordChip(chip, active = false)
            val params = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { marginEnd = dp(6) }
            row.addView(chip, params)
        }
    }

    private fun selectWord(index: Int) {
        val word = currentWords.getOrNull(index) ?: return
        selectedWord = index
        updateWordChipStyles()
        val header = buildString {
            append(word.surface)
            if (word.reading.isNotEmpty() && word.reading != word.surface) {
                append(" (").append(word.reading).append(')')
            }
            if (word.romaji.isNotEmpty()) {
                append(" · ").append(word.romaji)
            }
            if (word.pitch.isNotEmpty()) {
                append(" · ").append(getString(R.string.screen_translate_pitch_badge, word.pitch))
            }
        }
        val lines = mutableListOf(header)
        val mainMeaning = word.meaning.ifEmpty {
            word.dictionary.ifEmpty { getString(R.string.screen_translate_word_hint) }
        }
        lines.add(mainMeaning)
        if (word.explanation.isNotEmpty()) {
            lines.add(word.explanation)
        }
        if (word.dictionary.isNotEmpty() && word.dictionary != word.meaning) {
            lines.add(getString(R.string.screen_translate_dict_prefix, word.dictionary))
        }
        wordDetail?.text = lines.joinToString("\n")
        wordDetail?.setTextColor(Color.rgb(232, 240, 241))
        wordActionsRow?.visibility = View.VISIBLE
        canvasView?.setData(currentWords, selectedWord, showFurigana)
    }

    private fun makeActionButton(label: String, onClick: () -> Unit): TextView {
        return TextView(this).apply {
            text = label
            textSize = 10.5f
            maxLines = 1
            isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
            minHeight = dp(32)
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            setPadding(dp(8), dp(4), dp(8), dp(4))
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(5).toFloat()
                setColor(Color.argb(255, 25, 105, 100))
                setStroke(1, Color.argb(140, 170, 210, 210))
            }
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply {
                marginEnd = dp(5)
            }
            setOnClickListener { onClick() }
        }
    }

    private fun resetAutoLuma() {
        autoRebaselineUntilMs = 0L
        worker.removeCallbacks(rebaselineSnapshotTask)
        worker.post {
            autoLumaGate.reset()
            lastAutoInspectMs = 0L
        }
    }

    private fun rebaselineAutoLuma(delayMs: Long = OVERLAY_SETTLE_DELAY_MS) {
        val deadline = SystemClock.uptimeMillis() + delayMs
        if (deadline > autoRebaselineUntilMs) {
            autoRebaselineUntilMs = deadline
        }
        worker.removeCallbacks(rebaselineSnapshotTask)
        worker.post {
            autoLumaGate.rebaseline()
            lastAutoInspectMs = 0L
        }
        worker.postDelayed(rebaselineSnapshotTask, delayMs)
    }

    private fun snapshotLatestAsBaseline() {
        if (ending || !contentVisible || captureBusy || busy) return
        val image = latest ?: return
        val width = image.width
        val height = image.height
        if (width <= 0 || height <= 0) return
        val plane = image.planes.firstOrNull() ?: return
        val sig = sampleCropLumaSignature(
            width = width,
            height = height,
            buffer = plane.buffer,
            rowStride = plane.rowStride,
            pixelStride = plane.pixelStride,
            cropLeft = cropLeft,
            cropTop = cropTop,
            cropRight = cropRight,
            cropBottom = cropBottom,
        )
        autoLumaGate.acceptBaseline(sig, SystemClock.uptimeMillis())
    }

    private fun onConfigUpdated(languageChanged: Boolean = false, shouldResetAuto: Boolean = false) {
        if (shouldResetAuto) {
            resetAutoLuma()
        } else if (!isAutoActive()) {
            triggers.clearAuto()
        }
        main.post {
            if (languageChanged) {
                rebuildOverlayForLanguage()
            } else {
                updateAutoToggleVisual()
                applyContentVisibility()
                if (panelMode == PanelMode.CAPTURE_PREVIEW) {
                    capturePreviewView?.setCrop(activeCrop())
                }
            }
        }
    }

    private fun speakWithFeedback(text: String) {
        if (text.isBlank()) return
        speakJapanese(this, text) { err ->
            if (err != null) {
                main.post {
                    val code = when (err) {
                        "no_voice", "network_only" -> "screen_translate_tts_no_voice"
                        "empty" -> "screen_translate_tts_empty"
                        else -> "screen_translate_tts_failed"
                    }
                    Toast.makeText(
                        this,
                        errorText(code, err),
                        Toast.LENGTH_LONG,
                    ).show()
                }
            }
        }
    }

    private fun exportWordToAnki(word: Word) {
        val err = shareToAnki(
            this,
            word.surface,
            word.reading,
            word.meaning.ifEmpty { word.dictionary },
            currentSourceText,
            currentTranslation,
            word.explanation,
        )
        if (err == null) {
            Toast.makeText(
                this,
                getString(R.string.screen_translate_anki_opened, word.surface),
                Toast.LENGTH_SHORT,
            ).show()
        } else {
            val code = when (err) {
                "empty" -> "screen_translate_anki_empty"
                else -> "screen_translate_anki_unreachable"
            }
            Toast.makeText(
                this,
                errorText(code, err),
                Toast.LENGTH_LONG,
            ).show()
        }
    }

    private fun clearWordHitViews() {
        for (view in wordHitViews) {
            runCatching { windowManager.removeView(view) }
        }
        wordHitViews.clear()
    }

    private fun rebuildWordHitViews() {
        clearWordHitViews()
        if (!overlayInstalled || ending || panelDesiredVisible || busy || currentWords.isEmpty()) return
        val (screenWidth, screenHeight) = screenSize()
        if (screenWidth <= 0 || screenHeight <= 0) return

        val boxes = currentWords.map { it.bbox?.toNormBox() }
        val clusters = clusterWordBoxes(boxes)
        val pad = dp(4)
        val hitOrigin = IntArray(2)
        for (cluster in clusters) {
            val leftPx = (cluster.left * screenWidth).roundToInt().minus(pad).coerceIn(0, screenWidth - 1)
            val topPx = (cluster.top * screenHeight).roundToInt().minus(pad).coerceIn(0, screenHeight - 1)
            val rightPx = (cluster.right * screenWidth).roundToInt().plus(pad).coerceIn(leftPx + dp(16), screenWidth)
            val bottomPx = (cluster.bottom * screenHeight).roundToInt().plus(pad).coerceIn(topPx + dp(20), screenHeight)
            val clusterIndices = cluster.indices
            val hit = View(this).apply {
                contentDescription = getString(R.string.screen_translate_word_hint)
                setOnTouchListener { view, event ->
                    when (event.actionMasked) {
                        MotionEvent.ACTION_DOWN -> true
                        MotionEvent.ACTION_UP -> {
                            val (sw, sh) = screenSize()
                            if (sw > 0 && sh > 0) {
                                view.getLocationOnScreen(hitOrigin)
                                val (nx, ny) = viewTouchToNormalized(
                                    touchX = event.x,
                                    touchY = event.y,
                                    viewOriginX = hitOrigin[0],
                                    viewOriginY = hitOrigin[1],
                                    screenWidth = sw,
                                    screenHeight = sh,
                                )
                                val tapped = findTappedWordIndex(
                                    boxes = boxes,
                                    clusterIndices = clusterIndices,
                                    normX = nx,
                                    normY = ny,
                                    screenWidth = sw,
                                    maxGapPx = dp(16).toFloat(),
                                )
                                if (tapped != null) {
                                    if (selectedWord == tapped && wordPopupView != null) {
                                        hideWordPopup()
                                    } else {
                                        selectWord(tapped)
                                        showWordPopup(tapped)
                                    }
                                }
                            }
                            true
                        }
                        else -> false
                    }
                }
            }
            val params = WindowManager.LayoutParams(
                max(dp(16), rightPx - leftPx),
                max(dp(20), bottomPx - topPx),
                overlayType(),
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                    WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                    WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                PixelFormat.TRANSLUCENT
            ).apply {
                gravity = Gravity.TOP or Gravity.START
                x = leftPx
                y = topPx
                applyFullScreenOverlayLayout(this)
            }
            runCatching {
                windowManager.addView(hit, params)
                wordHitViews.add(hit)
            }
        }
    }

    private fun hideWordPopup() {
        val existing = wordPopupView
        wordPopupView = null
        wordPopupParams = null
        if (existing != null) {
            runCatching { windowManager.removeView(existing) }
        }
        if (!panelDesiredVisible && selectedWord != null) {
            selectedWord = null
            updateWordChipStyles()
            canvasView?.setData(currentWords, null, showFurigana)
        }
        updateCaptionVisibility()
        rebaselineAutoLuma()
    }

    private fun showWordPopup(index: Int) {
        val word = currentWords.getOrNull(index) ?: return
        val box = word.bbox ?: return
        val oldPopup = wordPopupView
        wordPopupView = null
        wordPopupParams = null
        if (oldPopup != null) {
            runCatching { windowManager.removeView(oldPopup) }
        }

        val (screenWidth, screenHeight) = screenSize()
        val maxCardWidth = min(dp(320), max(dp(200), screenWidth - dp(24)))
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(10))
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(10).toFloat()
                setColor(Color.argb(244, 15, 24, 28))
                setStroke(dp(1), Color.argb(175, 145, 185, 190))
            }
            setOnTouchListener { _, event ->
                if (event.actionMasked == MotionEvent.ACTION_OUTSIDE) {
                    hideWordPopup()
                }
                false
            }
        }

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val titleStack = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        val headText = buildString {
            append(word.surface)
            if (word.reading.isNotEmpty() && word.reading != word.surface) {
                append("  ").append(word.reading)
            }
            if (word.romaji.isNotEmpty()) {
                append("  ").append(word.romaji)
            }
        }
        titleStack.addView(TextView(this).apply {
            text = headText
            setTextColor(Color.WHITE)
            textSize = 14f
            setTypeface(typeface, android.graphics.Typeface.BOLD)
        })
        if (word.pitch.isNotEmpty()) {
            titleStack.addView(TextView(this).apply {
                text = getString(R.string.screen_translate_pitch_badge, word.pitch)
                setTextColor(Color.rgb(255, 214, 138))
                textSize = 11f
            })
        }
        header.addView(titleStack, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        header.addView(TextView(this).apply {
            text = "×"
            contentDescription = getString(R.string.screen_translate_close)
            setTextColor(Color.WHITE)
            textSize = 18f
            gravity = Gravity.CENTER
            minWidth = dp(36)
            minHeight = dp(36)
            setOnClickListener { hideWordPopup() }
        })
        card.addView(header)

        val mainMeaning = word.meaning.ifEmpty {
            word.dictionary.ifEmpty { getString(R.string.screen_translate_word_hint) }
        }
        card.addView(TextView(this).apply {
            text = mainMeaning
            setTextColor(Color.WHITE)
            textSize = 13f
            setPadding(0, dp(4), 0, dp(2))
        })
        if (word.explanation.isNotEmpty()) {
            card.addView(TextView(this).apply {
                text = word.explanation
                setTextColor(Color.rgb(190, 212, 214))
                textSize = 12f
                maxLines = 4
                ellipsize = TextUtils.TruncateAt.END
                setPadding(0, dp(2), 0, dp(2))
            })
        }
        if (word.dictionary.isNotEmpty() && word.dictionary != word.meaning) {
            card.addView(TextView(this).apply {
                text = getString(R.string.screen_translate_dict_prefix, word.dictionary)
                setTextColor(Color.rgb(150, 178, 180))
                textSize = 11f
                maxLines = 2
                ellipsize = TextUtils.TruncateAt.END
                setPadding(0, dp(2), 0, dp(4))
            })
        }

        val actionsScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            setPadding(0, dp(4), 0, 0)
        }
        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        val spokenWord = word.reading.ifEmpty { word.surface }
        actions.addView(makeActionButton(getString(R.string.screen_translate_speak_word)) {
            speakWithFeedback(spokenWord)
        })
        actions.addView(makeActionButton(getString(R.string.screen_translate_speak_sentence)) {
            speakWithFeedback(currentSourceText)
        })
        actions.addView(makeActionButton(getString(R.string.screen_translate_add_anki)) {
            exportWordToAnki(word)
        })
        actionsScroll.addView(actions)
        card.addView(actionsScroll)

        card.measure(
            View.MeasureSpec.makeMeasureSpec(maxCardWidth, View.MeasureSpec.AT_MOST),
            View.MeasureSpec.makeMeasureSpec(screenHeight, View.MeasureSpec.AT_MOST),
        )
        val measuredW = min(maxCardWidth, max(dp(180), card.measuredWidth))
        val measuredH = card.measuredHeight.coerceAtLeast(dp(80))
        val centerX = ((box.x + box.width * 0.5f) * screenWidth).roundToInt()
        val maxX = max(dp(12), screenWidth - measuredW - dp(12))
        val xPos = (centerX - measuredW / 2).coerceIn(dp(12), maxX)
        val wordTopPx = (box.y * screenHeight).roundToInt()
        val wordBottomPx = ((box.y + box.height) * screenHeight).roundToInt()
        val maxY = max(dp(12), screenHeight - measuredH - dp(12))
        val yPos = if (box.y > 0.38f) {
            (wordTopPx - measuredH - dp(8)).coerceIn(dp(12), maxY)
        } else {
            (wordBottomPx + dp(8)).coerceIn(dp(12), maxY)
        }

        val params = WindowManager.LayoutParams(
            measuredW,
            WindowManager.LayoutParams.WRAP_CONTENT,
            overlayType(),
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
                WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = xPos
            y = yPos
            applyFullScreenOverlayLayout(this)
        }
        runCatching {
            windowManager.addView(card, params)
            wordPopupView = card
            wordPopupParams = params
            updateCaptionVisibility()
        }
        rebaselineAutoLuma()
    }

    /** Returns false when the frame came from a reader being replaced. */
    private fun inspectAutoModeLuma(image: Image): Boolean {
        val (sw, sh) = screenSize()
        if ((image.width > image.height) != (sw > sh)) {
            resizeCapture(sw, sh)
            autoLumaGate.rebaseline()
            autoRebaselineUntilMs = SystemClock.uptimeMillis() + OVERLAY_SETTLE_DELAY_MS
            lastAutoInspectMs = 0L
            return false
        }
        val now = SystemClock.uptimeMillis()
        val inRebaselineWindow = now < autoRebaselineUntilMs
        val minStep = if (inRebaselineWindow) 50L else autoIntervalMs
        if (now - lastAutoInspectMs < minStep) return true
        lastAutoInspectMs = now
        val width = image.width
        val height = image.height
        if (width <= 0 || height <= 0) return true
        val plane = image.planes.firstOrNull() ?: return true
        val sig = sampleCropLumaSignature(
            width = width,
            height = height,
            buffer = plane.buffer,
            rowStride = plane.rowStride,
            pixelStride = plane.pixelStride,
            cropLeft = cropLeft,
            cropTop = cropTop,
            cropRight = cropRight,
            cropBottom = cropBottom,
        )
        if (inRebaselineWindow) {
            autoLumaGate.acceptBaseline(sig, now)
            return true
        }
        if (autoLumaGate.observe(sig, now, autoSettleMs)) {
            Log.i(TAG, "auto trigger t=$now settle=$autoSettleMs")
            triggers.requestAuto()
        }
        return true
    }

    private fun buildHistory(payload: JSONObject, currentId: String) {
        val history = payload.optJSONArray("history") ?: return
        val lines = mutableListOf<String>()
        for (index in 0 until history.length()) {
            if (lines.size >= 3) break
            val item = history.optJSONObject(index) ?: continue
            if (item.optString("id", "") == currentId) continue
            val source = item.optString("sourceText", "").replace('\n', ' ')
            val translation = item.optString("translation", "").replace('\n', ' ')
            if (source.isBlank() && translation.isBlank()) continue
            lines.add("• $source\n  $translation")
        }
        historyView?.text = lines.joinToString("\n")
        val visible = lines.isNotEmpty()
        historyTitle?.visibility = if (visible) View.VISIBLE else View.GONE
        historyView?.visibility = if (visible) View.VISIBLE else View.GONE
    }

    private fun renderError(code: String, message: String) {
        main.post { renderErrorOnMain(code, message) }
    }

    private fun errorText(code: String, fallback: String): String {
        val id = when (code) {
            "screen_translate_disabled" -> R.string.screen_translate_error_disabled
            "screen_translate_no_key" -> R.string.screen_translate_error_no_key
            "screen_translate_no_game" -> R.string.screen_translate_error_no_game
            "screen_translate_no_text" -> R.string.screen_translate_error_no_text
            "screen_translate_busy" -> R.string.screen_translate_error_busy
            "screen_translate_unsupported" -> R.string.screen_translate_error_unsupported
            "screen_translate_provider_key_rejected" -> R.string.screen_translate_error_provider_key_rejected
            "screen_translate_provider_model_invalid" -> R.string.screen_translate_error_provider_model_invalid
            "screen_translate_provider_rate_limited" -> R.string.screen_translate_error_provider_rate_limited
            "screen_translate_provider_timeout" -> R.string.screen_translate_error_provider_timeout
            "screen_translate_provider_network" -> R.string.screen_translate_error_provider_network
            "screen_translate_provider_invalid_json" -> R.string.screen_translate_error_provider_invalid_json
            "screen_translate_provider_invalid_response" -> R.string.screen_translate_error_provider_invalid_response
            "screen_translate_provider_rejected" -> R.string.screen_translate_error_provider_rejected
            "screen_translate_provider_error" -> R.string.screen_translate_error_provider_error
            "screen_translate_provider_not_configured" -> R.string.screen_translate_error_provider_not_configured
            "screen_translate_provider_url_invalid" -> R.string.screen_translate_error_provider_url_invalid
            "screen_translate_model_download_failed" -> R.string.screen_translate_error_model_download_failed
            "screen_translate_model_corrupt" -> R.string.screen_translate_error_model_corrupt
            "screen_translate_ocr_failed" -> R.string.screen_translate_error_ocr_failed
            "screen_translate_capture_unavailable" -> R.string.screen_translate_error_capture_unavailable
            "screen_translate_capture_protected" -> R.string.screen_translate_error_capture_protected
            "screen_translate_capture_timeout" -> R.string.screen_translate_error_capture_timeout
            "screen_translate_target_changed" -> R.string.screen_translate_error_target_changed
            "screen_translate_android_not_running" -> R.string.screen_translate_error_android_not_running
            "screen_translate_secret_error" -> R.string.screen_translate_error_secret_error
            "screen_translate_no_key_or_dict" -> R.string.screen_translate_error_no_key_or_dict
            "screen_translate_tts_no_voice" -> R.string.screen_translate_error_tts_no_voice
            "screen_translate_tts_failed" -> R.string.screen_translate_error_tts_failed
            "screen_translate_anki_unreachable" -> R.string.screen_translate_error_anki_unavailable
            "screen_translate_error_internal" -> R.string.screen_translate_error_internal
            else -> return fallback
        }
        return getString(id)
    }

    private fun renderErrorOnMain(code: String, message: String) {
        if (ending) return
        lastResultPayload = null
        lastErrorCode = code
        lastErrorMessage = message
        val text = errorText(code, message)
        currentWords = emptyList()
        currentGrammar = emptyList()
        currentSourceText = ""
        currentTranslation = ""
        selectedWord = null
        hideWordPopup()
        clearWordHitViews()
        canvasView?.setData(emptyList(), null, false)
        wordRow?.removeAllViews()
        wordDetail?.text = ""
        historyTitle?.visibility = View.GONE
        historyView?.visibility = View.GONE
        panelTitle?.text = getString(R.string.screen_translate_title)
        panelMeta?.text = ""
        translationView?.setTextColor(Color.rgb(255, 180, 180))
        translationView?.text = text
        sentenceNoteView?.visibility = View.GONE
        grammarPanelView?.text = getString(R.string.screen_translate_grammar_empty)
        originalTitle?.visibility = View.GONE
        originalView?.text = ""
        originalView?.visibility = View.GONE
        wordDetail?.setTextColor(Color.rgb(170, 190, 194))
        wordActionsRow?.visibility = View.GONE
        showDetails(false)
        showCaption(text, isError = true)
        applyPanelTab()
        fabContainer?.visibility = View.VISIBLE
        Log.w(TAG, "error shown code=$code")
        rebaselineAutoLuma()
    }

    // --- Notification ----------------------------------------------------

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= 26) {
            val manager = getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(
                NotificationChannel(
                    CHANNEL,
                    getString(R.string.screen_translate_channel),
                    NotificationManager.IMPORTANCE_LOW
                ).apply {
                    description = getString(R.string.screen_translate_notification_hint)
                    setShowBadge(false)
                }
            )
        }
    }

    private fun buildNotification(): Notification {
        val launch = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val contentIntent = PendingIntent.getActivity(
            this,
            0,
            launch,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, ScreenTranslateService::class.java)
                .setAction(ACTION_STOP)
                .putExtra("session", session),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            Notification.Builder(this, CHANNEL)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle(getString(R.string.screen_translate_notification_title))
            .setContentText(getString(R.string.screen_translate_notification_hint))
            .setStyle(Notification.BigTextStyle().bigText(getString(R.string.screen_translate_notification_hint)))
            .setContentIntent(contentIntent)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(
                Notification.Action.Builder(
                    null,
                    getString(R.string.screen_translate_stop),
                    stopIntent
                ).build()
            )
            .build()
    }

    private class CappedScrollView(context: Context) : ScrollView(context) {
        var maxHeight: Int = Int.MAX_VALUE

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val capped = View.MeasureSpec.makeMeasureSpec(
                maxHeight.coerceAtLeast(0),
                View.MeasureSpec.AT_MOST,
            )
            super.onMeasure(widthMeasureSpec, capped)
        }
    }

    private inner class CapturePreviewView(context: Context) : View(context) {
        private var frame: Bitmap? = null
        private var crop = activeCrop()
        private val density = resources.displayMetrics.density
        private val bitmapPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        private val shadePaint = Paint().apply { color = Color.argb(105, 0, 0, 0) }
        private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(255, 199, 92)
            style = Paint.Style.STROKE
            strokeWidth = 2f * density
            pathEffect = DashPathEffect(floatArrayOf(9f * density, 6f * density), 0f)
        }

        fun setBitmap(value: Bitmap?) {
            frame = value
            invalidate()
        }

        fun setCrop(value: OverlayCrop) {
            crop = value
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val bitmap = frame ?: return
            if (bitmap.isRecycled || bitmap.width <= 0 || bitmap.height <= 0) return
            val viewW = width.toFloat()
            val viewH = height.toFloat()
            if (viewW <= 0f || viewH <= 0f) return
            val scale = min(viewW / bitmap.width, viewH / bitmap.height)
            val drawW = bitmap.width * scale
            val drawH = bitmap.height * scale
            val left = (viewW - drawW) / 2f
            val top = (viewH - drawH) / 2f
            val dst = RectF(left, top, left + drawW, top + drawH)
            canvas.drawBitmap(
                bitmap,
                android.graphics.Rect(0, 0, bitmap.width, bitmap.height),
                dst,
                bitmapPaint,
            )
            val cropRect = RectF(
                dst.left + crop.left * dst.width(),
                dst.top + crop.top * dst.height(),
                dst.left + crop.right * dst.width(),
                dst.top + crop.bottom * dst.height(),
            )
            canvas.drawRect(0f, 0f, viewW, cropRect.top, shadePaint)
            canvas.drawRect(0f, cropRect.bottom, viewW, viewH, shadePaint)
            canvas.drawRect(0f, cropRect.top, cropRect.left, cropRect.bottom, shadePaint)
            canvas.drawRect(cropRect.right, cropRect.top, viewW, cropRect.bottom, shadePaint)
            canvas.drawRoundRect(cropRect, 4f * density, 4f * density, borderPaint)
        }
    }

    // --- Native pass-through furigana canvas ------------------------------

    private inner class TranslateOverlayView(context: Context) : View(context) {
        private var words: List<Word> = emptyList()
        private var selected: Int? = null
        private var readingsVisible: Boolean = true
        private var cropGuide: OverlayCrop? = null
        private val density = resources.displayMetrics.density
        private val guideShadePaint = Paint().apply {
            color = Color.argb(72, 0, 0, 0)
            style = Paint.Style.FILL
        }
        private val cropGuideBorderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(255, 199, 92)
            style = Paint.Style.STROKE
            strokeWidth = 2.5f * density
            pathEffect = DashPathEffect(floatArrayOf(9f * density, 6f * density), 0f)
        }
        private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(248, 250, 250)
            textAlign = Paint.Align.LEFT
        }
        private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.argb(220, 0, 0, 0)
            style = Paint.Style.STROKE
            strokeJoin = Paint.Join.ROUND
            textAlign = Paint.Align.LEFT
        }
        private val highlightPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(255, 199, 92)
            style = Paint.Style.STROKE
            strokeWidth = 3f * density
        }
        private val highlightFill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.argb(40, 255, 199, 92)
            style = Paint.Style.FILL
        }
        private val tapHintPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.argb(110, 120, 225, 215)
            style = Paint.Style.STROKE
            strokeWidth = 1.5f * density
        }

        private val screenOrigin = IntArray(2)

        fun setData(words: List<Word>, selected: Int?, readingsVisible: Boolean) {
            this.words = words
            this.selected = selected
            this.readingsVisible = readingsVisible
            invalidate()
        }

        fun setCropGuide(value: OverlayCrop?) {
            cropGuide = value
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val (screenWidth, screenHeight) = screenSize()
            if (screenWidth <= 0 || screenHeight <= 0) return
            getLocationOnScreen(screenOrigin)
            val originX = screenOrigin[0]
            val originY = screenOrigin[1]

            cropGuide?.let { guide ->
                val pxBox = normalizedToViewBox(
                    NormBox(
                        guide.left,
                        guide.top,
                        (guide.right - guide.left).coerceAtLeast(0f),
                        (guide.bottom - guide.top).coerceAtLeast(0f),
                    ),
                    screenWidth,
                    screenHeight,
                    originX,
                    originY,
                )
                val rect = RectF(pxBox.left, pxBox.top, pxBox.right, pxBox.bottom)
                val viewW = width.toFloat()
                val viewH = height.toFloat()
                val left = rect.left.coerceIn(0f, viewW)
                val top = rect.top.coerceIn(0f, viewH)
                val right = rect.right.coerceIn(0f, viewW)
                val bottom = rect.bottom.coerceIn(0f, viewH)
                canvas.drawRect(0f, 0f, viewW, top, guideShadePaint)
                canvas.drawRect(0f, bottom, viewW, viewH, guideShadePaint)
                canvas.drawRect(0f, top, left, bottom, guideShadePaint)
                canvas.drawRect(right, top, viewW, bottom, guideShadePaint)
                canvas.drawRoundRect(rect, 5f * density, 5f * density, cropGuideBorderPaint)
            }

            if (words.isEmpty()) return
            for ((index, word) in words.withIndex()) {
                val box = word.bbox ?: continue
                if (box.width <= 0f || box.height <= 0f) continue
                val pxBox = normalizedToViewBox(box.toNormBox(), screenWidth, screenHeight, originX, originY)
                val rect = RectF(pxBox.left, pxBox.top, pxBox.right, pxBox.bottom)
                if (selected == index) {
                    canvas.drawRoundRect(rect, 6f * density, 6f * density, highlightFill)
                    canvas.drawRoundRect(rect, 6f * density, 6f * density, highlightPaint)
                } else {
                    canvas.drawLine(rect.left, rect.bottom, rect.right, rect.bottom, tapHintPaint)
                }
                if (!readingsVisible) continue
                val ruby = word.rubyBox ?: continue
                val pxRuby = normalizedToViewBox(ruby.toNormBox(), screenWidth, screenHeight, originX, originY)
                rect.set(pxRuby.left, pxRuby.top, pxRuby.right, pxRuby.bottom)
                val reading = if (furiganaMode == "romaji" && word.rubyRomaji.isNotEmpty()) {
                    word.rubyRomaji
                } else {
                    word.ruby
                }
                if (reading.isEmpty()) continue
                val desired = min(14f * density, rect.height() * 0.44f)
                fillPaint.textSize = desired
                val maxWidth = rect.width()
                val measured = fillPaint.measureText(reading)
                if (measured > maxWidth && maxWidth > 1f) {
                    fillPaint.textSize = desired * maxWidth / measured
                }
                strokePaint.textSize = fillPaint.textSize
                strokePaint.strokeWidth = min(2f * density, fillPaint.textSize * 0.22f)
                val metrics = fillPaint.fontMetrics
                var baseline = rect.top - metrics.descent
                if (baseline + metrics.ascent < 2f * density) {
                    baseline = 2f * density - metrics.ascent
                }
                val textWidth = fillPaint.measureText(reading)
                val x = ((rect.left + rect.right) / 2f) - textWidth / 2f
                canvas.drawText(reading, x, baseline, strokePaint)
                canvas.drawText(reading, x, baseline, fillPaint)
            }
        }
    }
}
