package com.atho.vnasyik

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScreenTranslateCoordsTest {
    @Test
    fun fullscreenZeroInsetMapsExactScreenPixels() {
        val box = NormBox(0.25f, 0.70f, 0.15f, 0.08f)
        val px = normalizedToViewBox(box, screenWidth = 2400, screenHeight = 1080, viewOriginX = 0, viewOriginY = 0)
        assertEquals(600f, px.left, 0.01f)
        assertEquals(756f, px.top, 0.01f)
        assertEquals(960f, px.right, 0.01f)
        assertEquals(842.4f, px.bottom, 0.05f)
    }

    @Test
    fun cutoutAndNavBarOffsetsCancelOutAgainstFullScreenMetrics() {
        // Landscape screen 2400x1080 where the overlay view starts after a 104px cutout
        // and ends before a 136px nav bar (view width is 2160px, not 2400px).
        val box = NormBox(0.50f, 0.80f, 0.10f, 0.05f)
        val drawn = normalizedToViewBox(box, screenWidth = 2400, screenHeight = 1080, viewOriginX = 104, viewOriginY = 0)
        // Drawn center inside view is (0.55 * 2400) - 104 = 1216px, at screenX = 1320px.
        assertEquals(1200f - 104f, drawn.left, 0.01f)
        assertEquals(1440f - 104f, drawn.right, 0.01f)

        // Touching the center of that drawn word on screen (hit window placed at originX=1180)
        val centerScreenX = 1320f
        val centerScreenY = 0.825f * 1080f
        val hitOriginX = 1180
        val hitOriginY = 840
        val (nx, ny) = viewTouchToNormalized(
            touchX = centerScreenX - hitOriginX,
            touchY = centerScreenY - hitOriginY,
            viewOriginX = hitOriginX,
            viewOriginY = hitOriginY,
            screenWidth = 2400,
            screenHeight = 1080,
        )
        assertEquals(0.55f, nx, 0.001f)
        assertEquals(0.825f, ny, 0.001f)
    }

    @Test
    fun portraitStatusBarInsetPreservesRoundtripHitSelection() {
        val words = listOf(
            NormBox(0.10f, 0.72f, 0.15f, 0.04f),
            NormBox(0.30f, 0.72f, 0.20f, 0.04f),
            NormBox(0.10f, 0.80f, 0.25f, 0.04f),
        )
        val clusters = clusterWordBoxes(words)
        assertEquals(2, clusters.size)
        assertEquals(listOf(0, 1), clusters[0].indices)
        assertEquals(listOf(2), clusters[1].indices)

        val drawnSecond = normalizedToViewBox(words[1], screenWidth = 1080, screenHeight = 2400, viewOriginX = 0, viewOriginY = 96)
        val touchX = (drawnSecond.left + drawnSecond.right) * 0.5f
        val touchY = (drawnSecond.top + drawnSecond.bottom) * 0.5f
        val (nx, ny) = viewTouchToNormalized(touchX, touchY, viewOriginX = 0, viewOriginY = 96, screenWidth = 1080, screenHeight = 2400)

        assertEquals(1, findTappedWordIndex(words, clusters[0].indices, nx, ny, screenWidth = 1080, maxGapPx = 32f))
        assertNull(findTappedWordIndex(words, clusters[0].indices, normX = 0.85f, normY = ny, screenWidth = 1080, maxGapPx = 32f))
    }
}
