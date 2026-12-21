package com.atho.vnasyik

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Normalized frame rectangle in `[0..1]` coordinates against the full physical capture. */
internal data class NormBox(val x: Float, val y: Float, val width: Float, val height: Float)

/** Rectangle in view-local pixel coordinates. */
internal data class PixelBox(val left: Float, val top: Float, val right: Float, val bottom: Float)

/** Contiguous horizontal word cluster in normalized full-screen coordinates. */
internal data class WordHitCluster(
    val indices: List<Int>,
    val left: Float,
    val top: Float,
    val right: Float,
    val bottom: Float,
)

/**
 * Map a normalized full-screen capture box into a view's local pixel coordinates.
 * Subtracting `viewOriginX` / `viewOriginY` keeps highlights and furigana aligned
 * even if WindowManager shifts the overlay window for a cutout or system bar.
 */
internal fun normalizedToViewBox(
    box: NormBox,
    screenWidth: Int,
    screenHeight: Int,
    viewOriginX: Int,
    viewOriginY: Int,
): PixelBox {
    val sw = max(1, screenWidth).toFloat()
    val sh = max(1, screenHeight).toFloat()
    val ox = viewOriginX.toFloat()
    val oy = viewOriginY.toFloat()
    val left = box.x * sw - ox
    val top = box.y * sh - oy
    val right = (box.x + box.width) * sw - ox
    val bottom = (box.y + box.height) * sh - oy
    return PixelBox(left, top, right, bottom)
}

/**
 * Convert view-local touch coordinates `(touchX, touchY)` into normalized full-screen
 * coordinates `[0..1]`, matching `normalizedToViewBox`.
 */
internal fun viewTouchToNormalized(
    touchX: Float,
    touchY: Float,
    viewOriginX: Int,
    viewOriginY: Int,
    screenWidth: Int,
    screenHeight: Int,
): Pair<Float, Float> {
    val sw = max(1, screenWidth).toFloat()
    val sh = max(1, screenHeight).toFloat()
    val nx = (viewOriginX.toFloat() + touchX) / sw
    val ny = (viewOriginY.toFloat() + touchY) / sh
    return nx to ny
}

/**
 * Group word boxes into tight horizontal line clusters so touch windows only wrap
 * recognized dialogue text lines instead of the whole screen.
 */
internal fun clusterWordBoxes(boxes: List<NormBox?>, maxClusters: Int = 6): List<WordHitCluster> {
    data class MutableCluster(
        val indices: MutableList<Int>,
        var left: Float,
        var top: Float,
        var right: Float,
        var bottom: Float,
    )

    val clusters = mutableListOf<MutableCluster>()
    for ((index, box) in boxes.withIndex()) {
        if (box == null || box.width <= 0f || box.height <= 0f) continue
        val right = box.x + box.width
        val bottom = box.y + box.height
        val cy = (box.y + bottom) * 0.5f
        val match = clusters.firstOrNull { cluster ->
            val ch = cluster.bottom - cluster.top
            val ccy = (cluster.top + cluster.bottom) * 0.5f
            val overlaps = min(bottom, cluster.bottom) > max(box.y, cluster.top)
            overlaps || abs(cy - ccy) <= max(box.height, ch) * 0.7f
        }
        if (match != null) {
            match.indices.add(index)
            match.left = min(match.left, box.x)
            match.top = min(match.top, box.y)
            match.right = max(match.right, right)
            match.bottom = max(match.bottom, bottom)
        } else if (clusters.size < maxClusters) {
            clusters.add(MutableCluster(mutableListOf(index), box.x, box.y, right, bottom))
        }
    }
    return clusters.map { WordHitCluster(it.indices.toList(), it.left, it.top, it.right, it.bottom) }
}

/**
 * Pick the exact tapped word inside `clusterIndices`, or the horizontally nearest word
 * within `maxGapPx` when tapping slightly between glyphs on the same line.
 */
internal fun findTappedWordIndex(
    boxes: List<NormBox?>,
    clusterIndices: List<Int>,
    normX: Float,
    normY: Float,
    screenWidth: Int,
    maxGapPx: Float,
): Int? {
    var exact: Int? = null
    var bestIdx: Int? = null
    var bestDist = Float.MAX_VALUE
    val tolY = 0.025f
    val maxGapNorm = maxGapPx / max(1, screenWidth).toFloat()
    for (idx in clusterIndices) {
        val box = boxes.getOrNull(idx) ?: continue
        if (normX >= box.x &&
            normX <= box.x + box.width &&
            normY >= box.y - tolY &&
            normY <= box.y + box.height + tolY
        ) {
            exact = idx
            break
        }
        if (normY < box.y - tolY || normY > box.y + box.height + tolY) continue
        val dx = when {
            normX < box.x -> box.x - normX
            normX > box.x + box.width -> normX - (box.x + box.width)
            else -> 0f
        }
        if (dx <= maxGapNorm && dx < bestDist) {
            bestDist = dx
            bestIdx = idx
        }
    }
    return exact ?: bestIdx
}
