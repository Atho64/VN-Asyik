package com.atho.vnasyik

import java.nio.ByteBuffer

/** Active tab inside the Android Screen Translate detail panel. */
internal enum class PanelTab {
    FURIGANA,
    TRANSLATION,
    GRAMMAR,
}

/** Normalized OCR crop rectangle used by the native Android overlay. */
internal data class OverlayCrop(
    val left: Float,
    val top: Float,
    val right: Float,
    val bottom: Float,
) {
    companion object {
        val DEFAULT = OverlayCrop(left = 0.05f, top = 0.58f, right = 0.95f, bottom = 0.94f)
    }
}

internal enum class OverlayCropEdge { LEFT, TOP, RIGHT, BOTTOM }

internal data class PendingCropUpdate(val gameId: String, val crop: OverlayCrop)

private const val MIN_OVERLAY_CROP_WIDTH = 0.05f
private const val MIN_OVERLAY_CROP_HEIGHT = 0.03f

private fun roundCropEdge(value: Float): Float =
    kotlin.math.round(value * 1000f) / 1000f

internal fun normalizeOverlayCrop(crop: OverlayCrop): OverlayCrop {
    val left = crop.left.coerceIn(0f, 1f - MIN_OVERLAY_CROP_WIDTH)
    val top = crop.top.coerceIn(0f, 1f - MIN_OVERLAY_CROP_HEIGHT)
    val right = crop.right.coerceIn(left + MIN_OVERLAY_CROP_WIDTH, 1f)
    val bottom = crop.bottom.coerceIn(top + MIN_OVERLAY_CROP_HEIGHT, 1f)
    return OverlayCrop(
        left = roundCropEdge(left),
        top = roundCropEdge(top),
        right = roundCropEdge(right),
        bottom = roundCropEdge(bottom),
    )
}

/** Adjust one crop edge by whole percent points while keeping the minimum area. */
internal fun adjustOverlayCrop(
    crop: OverlayCrop,
    edge: OverlayCropEdge,
    deltaPercent: Int,
): OverlayCrop {
    val normalized = normalizeOverlayCrop(crop)
    var left = kotlin.math.round(normalized.left * 100f).toInt()
    var top = kotlin.math.round(normalized.top * 100f).toInt()
    var right = kotlin.math.round(normalized.right * 100f).toInt()
    var bottom = kotlin.math.round(normalized.bottom * 100f).toInt()
    when (edge) {
        OverlayCropEdge.LEFT -> left = (left + deltaPercent).coerceIn(0, (right - 5).coerceAtLeast(0))
        OverlayCropEdge.TOP -> top = (top + deltaPercent).coerceIn(0, (bottom - 3).coerceAtLeast(0))
        OverlayCropEdge.RIGHT -> right = (right + deltaPercent).coerceIn(left + 5, 100)
        OverlayCropEdge.BOTTOM -> bottom = (bottom + deltaPercent).coerceIn(top + 3, 100)
    }
    return OverlayCrop(left / 100f, top / 100f, right / 100f, bottom / 100f)
}

/**
 * Keep only one overlay surface visible at a time: hide the top/bottom caption
 * bar whenever the detail panel or word popup is open, or while busy reading.
 */
internal fun shouldShowCaptionBar(
    captionText: String?,
    isError: Boolean,
    showTranslation: Boolean,
    panelOpen: Boolean,
    wordPopupOpen: Boolean,
    busy: Boolean,
): Boolean {
    if (busy || panelOpen || wordPopupOpen || captionText.isNullOrBlank()) {
        return false
    }
    return isError || showTranslation
}

/** Fall back to Translation when Grammar is disabled in settings. */
internal fun resolveActivePanelTab(requested: PanelTab, showGrammar: Boolean): PanelTab {
    return if (requested == PanelTab.GRAMMAR && !showGrammar) {
        PanelTab.TRANSLATION
    } else {
        requested
    }
}

/** Map the app language preference to the overlay's two supported locales. */
internal fun normalizeOverlayLanguage(tag: String?): String {
    val base = tag?.trim()?.lowercase()?.substringBefore('-') ?: return "en"
    return if (base == "id") "id" else "en"
}

internal const val TRIGGER_NONE = 0
internal const val TRIGGER_MANUAL = 1
internal const val TRIGGER_AUTO = 2

/**
 * Pending overlay triggers. Manual bubble/panel taps always win (they run one
 * full analysis even while Auto Mode is on); auto settle triggers are separate
 * so the Rust side can send them through the text-deduplicating Auto path.
 * A consume while busy returns none without dropping a queued tap.
 */
internal class TriggerQueue {
    private var manual = false
    private var auto = false

    @Synchronized
    fun requestManual() {
        manual = true
    }

    @Synchronized
    fun requestAuto() {
        auto = true
    }

    @Synchronized
    fun clearAuto() {
        auto = false
    }

    @Synchronized
    fun clear() {
        manual = false
        auto = false
    }

    @Synchronized
    fun consume(busy: Boolean): Int {
        if (busy) return TRIGGER_NONE
        val result = when {
            manual -> TRIGGER_MANUAL
            auto -> TRIGGER_AUTO
            else -> TRIGGER_NONE
        }
        manual = false
        auto = false
        return result
    }
}

/** Mirrors `vn_core::screen_translate::auto` visual diff constants. */
internal const val AUTO_GRID_W = 64
internal const val AUTO_GRID_H = 24
internal const val AUTO_LUMA_BLOCK = 4
internal const val AUTO_STRONG_PIXEL_DELTA = 24
internal const val AUTO_STRONG_CHANGE_RATIO = 0.008f
internal const val AUTO_VISUAL_DIFF_THRESHOLD = 0.05f

/**
 * Downsample the crop region of an RGBA_8888 frame into a 64x24 luma grid.
 * Each cell averages a 4x4 sample pattern across the cell (mirroring Rust's
 * `sample_crop_luma`), so text strokes raise the cell average while a small
 * cursor or caret touches at most a cell or two.
 */
internal fun sampleCropLumaSignature(
    width: Int,
    height: Int,
    buffer: ByteBuffer,
    rowStride: Int,
    pixelStride: Int,
    cropLeft: Float,
    cropTop: Float,
    cropRight: Float,
    cropBottom: Float,
): IntArray {
    val signature = IntArray(AUTO_GRID_W * AUTO_GRID_H)
    if (width <= 0 || height <= 0) return signature
    val x0 = (cropLeft * width).toInt().coerceIn(0, width - 1)
    val y0 = (cropTop * height).toInt().coerceIn(0, height - 1)
    val x1 = (cropRight * width).toInt().coerceIn(x0 + 1, width)
    val y1 = (cropBottom * height).toInt().coerceIn(y0 + 1, height)
    val spanX = x1 - x0
    val spanY = y1 - y0
    var out = 0
    for (gy in 0 until AUTO_GRID_H) {
        val cy0 = y0 + (gy * spanY) / AUTO_GRID_H
        val cy1 = (y0 + ((gy + 1) * spanY) / AUTO_GRID_H)
            .coerceAtLeast(cy0 + 1)
            .coerceAtMost(y1)
        for (gx in 0 until AUTO_GRID_W) {
            val cx0 = x0 + (gx * spanX) / AUTO_GRID_W
            val cx1 = (x0 + ((gx + 1) * spanX) / AUTO_GRID_W)
                .coerceAtLeast(cx0 + 1)
                .coerceAtMost(x1)
            var sum = 0
            var count = 0
            for (sy in 0 until AUTO_LUMA_BLOCK) {
                val py = (cy0 + (sy * (cy1 - cy0)) / AUTO_LUMA_BLOCK)
                    .coerceAtMost(cy1 - 1)
                    .coerceIn(0, height - 1)
                val rowBase = py * rowStride
                for (sx in 0 until AUTO_LUMA_BLOCK) {
                    val px = (cx0 + (sx * (cx1 - cx0)) / AUTO_LUMA_BLOCK)
                        .coerceAtMost(cx1 - 1)
                        .coerceIn(0, width - 1)
                    val offset = rowBase + px * pixelStride
                    if (offset + 2 < buffer.limit()) {
                        val r = buffer.get(offset).toInt() and 0xFF
                        val g = buffer.get(offset + 1).toInt() and 0xFF
                        val b = buffer.get(offset + 2).toInt() and 0xFF
                        sum += (r * 77 + g * 150 + b * 29) shr 8
                    }
                    count += 1
                }
            }
            signature[out] = if (count > 0) sum / count else 0
            out += 1
        }
    }
    return signature
}

internal data class AutoLumaDelta(val meanDiff: Float, val strongRatio: Float)

internal fun autoLumaDelta(a: IntArray, b: IntArray): AutoLumaDelta {
    if (a.isEmpty() || a.size != b.size) return AutoLumaDelta(1f, 1f)
    var diffSum = 0L
    var strongCount = 0
    for (i in a.indices) {
        val delta = kotlin.math.abs(a[i] - b[i])
        diffSum += delta.toLong()
        if (delta >= AUTO_STRONG_PIXEL_DELTA) strongCount += 1
    }
    return AutoLumaDelta(
        meanDiff = diffSum.toFloat() / (a.size.toFloat() * 255f),
        strongRatio = strongCount.toFloat() / a.size.toFloat(),
    )
}

/**
 * Whether two 64x24 luma signatures differ enough to count as a visual change.
 * Raised thresholds ignore a small cursor/caret or subtle background shimmer.
 */
internal fun autoLumaDiffers(a: IntArray, b: IntArray): Boolean {
    if (a.isEmpty() || a.size != b.size) return true
    val delta = autoLumaDelta(a, b)
    return delta.strongRatio >= AUTO_STRONG_CHANGE_RATIO ||
        delta.meanDiff > AUTO_VISUAL_DIFF_THRESHOLD
}

/**
 * Pure auto-mode frame gate mirroring `vn_core::screen_translate::auto::AutoGuard::observe_luma`.
 * A differing frame is only accepted after the next observation still matches it,
 * so continuous animation never resets the settle timer or triggers OCR.
 *
 * Call [reset] when Auto Mode is enabled/resumed or the crop changes so the
 * current screen triggers once after settling. Call [rebaseline] after our own
 * overlay changes (result, error, panel, popup, capture restore) so the updated
 * screen becomes the settled baseline without firing another OCR cycle.
 */
internal class AutoLumaGate {
    private var lastLuma: IntArray? = null
    private var pendingLuma: IntArray? = null
    private var pendingSinceMs = 0L
    private var changedAtMs = 0L
    private var triggeredForChange = false
    private var suppressInitialTrigger = false

    fun reset() {
        lastLuma = null
        pendingLuma = null
        pendingSinceMs = 0L
        changedAtMs = 0L
        triggeredForChange = false
        suppressInitialTrigger = false
    }

    /**
     * Drop the previous baseline after our own overlay mutates pixels so the
     * next frame is adopted as an already-settled baseline (no trigger until a
     * subsequent scene change occurs).
     */
    fun rebaseline() {
        lastLuma = null
        pendingLuma = null
        pendingSinceMs = 0L
        changedAtMs = 0L
        triggeredForChange = true
        suppressInitialTrigger = true
    }

    /**
     * Adopt [signature] directly as the current settled baseline without
     * scheduling a trigger. Used during the post-overlay settle window so
     * compositor-delayed overlay frames replace any pre-overlay baseline.
     */
    fun acceptBaseline(signature: IntArray, nowMs: Long) {
        lastLuma = signature.copyOf()
        pendingLuma = null
        pendingSinceMs = 0L
        changedAtMs = nowMs
        triggeredForChange = true
        suppressInitialTrigger = false
    }

    /** Returns true once the scene has settled long enough to trigger OCR. */
    fun observe(signature: IntArray, nowMs: Long, settleMs: Long): Boolean {
        val prev = lastLuma
        if (prev == null || prev.size != signature.size) {
            if (suppressInitialTrigger) {
                acceptBaseline(signature, nowMs)
            } else {
                accept(signature, nowMs)
            }
            return false
        }
        if (autoLumaDiffers(prev, signature)) {
            val pending = pendingLuma
            if (pending != null && pending.size == signature.size && !autoLumaDiffers(pending, signature)) {
                val firstSeen = if (pendingSinceMs > 0L) pendingSinceMs else nowMs
                accept(signature, firstSeen)
            } else {
                pendingLuma = signature.copyOf()
                pendingSinceMs = nowMs
                return false
            }
        } else {
            pendingLuma = null
            pendingSinceMs = 0L
        }
        if (!triggeredForChange && nowMs - changedAtMs >= settleMs) {
            triggeredForChange = true
            return true
        }
        return false
    }

    private fun accept(signature: IntArray, firstSeenMs: Long) {
        lastLuma = signature.copyOf()
        pendingLuma = null
        pendingSinceMs = 0L
        changedAtMs = firstSeenMs
        triggeredForChange = false
        suppressInitialTrigger = false
    }
}
