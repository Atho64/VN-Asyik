package com.atho.vnasyik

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
