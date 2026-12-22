package com.atho.vnasyik

import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenTranslateUiStateTest {
    @Test
    fun captionBarHidesWhenPanelOrWordPopupOrBusyIsActive() {
        assertTrue(
            shouldShowCaptionBar(
                captionText = "Aku tidak mau menyerah.",
                isError = false,
                showTranslation = true,
                panelOpen = false,
                wordPopupOpen = false,
                busy = false,
            ),
        )
        assertFalse(
            shouldShowCaptionBar(
                captionText = "Aku tidak mau menyerah.",
                isError = false,
                showTranslation = true,
                panelOpen = true,
                wordPopupOpen = false,
                busy = false,
            ),
        )
        assertFalse(
            shouldShowCaptionBar(
                captionText = "Aku tidak mau menyerah.",
                isError = false,
                showTranslation = true,
                panelOpen = false,
                wordPopupOpen = true,
                busy = false,
            ),
        )
        assertFalse(
            shouldShowCaptionBar(
                captionText = "Aku tidak mau menyerah.",
                isError = false,
                showTranslation = true,
                panelOpen = false,
                wordPopupOpen = false,
                busy = true,
            ),
        )
        assertFalse(
            shouldShowCaptionBar(
                captionText = "Aku tidak mau menyerah.",
                isError = false,
                showTranslation = false,
                panelOpen = false,
                wordPopupOpen = false,
                busy = false,
            ),
        )
        assertTrue(
            shouldShowCaptionBar(
                captionText = "OCR gagal membaca layar.",
                isError = true,
                showTranslation = false,
                panelOpen = false,
                wordPopupOpen = false,
                busy = false,
            ),
        )
        assertFalse(
            shouldShowCaptionBar(
                captionText = "   ",
                isError = false,
                showTranslation = true,
                panelOpen = false,
                wordPopupOpen = false,
                busy = false,
            ),
        )
    }

    @Test
    fun grammarTabFallsBackToTranslationWhenDisabled() {
        assertEquals(PanelTab.TRANSLATION, resolveActivePanelTab(PanelTab.GRAMMAR, showGrammar = false))
        assertEquals(PanelTab.GRAMMAR, resolveActivePanelTab(PanelTab.GRAMMAR, showGrammar = true))
        assertEquals(PanelTab.FURIGANA, resolveActivePanelTab(PanelTab.FURIGANA, showGrammar = false))
        assertEquals(PanelTab.TRANSLATION, resolveActivePanelTab(PanelTab.TRANSLATION, showGrammar = false))
    }

    @Test
    fun overlayCropAdjustsInPercentStepsAndClampsToMinimumSize() {
        val start = OverlayCrop.DEFAULT
        val left = adjustOverlayCrop(start, OverlayCropEdge.LEFT, 1)
        assertEquals(0.06f, left.left, 0.0001f)
        val clampedLeft = adjustOverlayCrop(start, OverlayCropEdge.LEFT, 200)
        assertEquals(0.90f, clampedLeft.left, 0.0001f)
        assertEquals(0.95f, clampedLeft.right, 0.0001f)
        val clampedRight = adjustOverlayCrop(start, OverlayCropEdge.RIGHT, -200)
        assertEquals(0.10f, clampedRight.right, 0.0001f)
        val clampedTop = adjustOverlayCrop(start, OverlayCropEdge.TOP, 200)
        assertEquals(0.91f, clampedTop.top, 0.0001f)
        assertEquals(0.94f, clampedTop.bottom, 0.0001f)
        val clampedBottom = adjustOverlayCrop(start, OverlayCropEdge.BOTTOM, -200)
        assertEquals(0.61f, clampedBottom.bottom, 0.0001f)
    }

    @Test
    fun overlayCropNormalizesInvalidEdges() {
        val inverted = normalizeOverlayCrop(OverlayCrop(0.9f, 0.98f, 0.1f, 0.2f))
        assertEquals(0.9f, inverted.left, 0.0001f)
        assertEquals(0.95f, inverted.right, 0.0001f)
        assertEquals(0.97f, inverted.top, 0.0001f)
        assertEquals(1.0f, inverted.bottom, 0.0001f)
    }

    @Test
    fun overlayLanguageFollowsTheAppPreferenceTags() {
        assertEquals("id", normalizeOverlayLanguage("id"))
        assertEquals("id", normalizeOverlayLanguage("ID"))
        assertEquals("id", normalizeOverlayLanguage("id-ID"))
        assertEquals("en", normalizeOverlayLanguage("en"))
        assertEquals("en", normalizeOverlayLanguage("en-US"))
        assertEquals("en", normalizeOverlayLanguage(""))
        assertEquals("en", normalizeOverlayLanguage(null))
        assertEquals("en", normalizeOverlayLanguage("fr"))
    }

    private fun solidSignature(value: Int): IntArray = IntArray(64 * 24) { value }

    @Test
    fun autoLumaIgnoresSmallMotionButDetectsLargeTextChange() {
        val base = solidSignature(40)
        // Small cursor/caret: 8 high-contrast samples plus a faint +5 shimmer.
        val cursor = IntArray(64 * 24) { 45 }
        for (i in 0 until 8) cursor[i] = 220
        assertFalse(autoLumaDiffers(base, cursor))

        val newLine = solidSignature(200)
        assertTrue(autoLumaDiffers(base, newLine))
    }

    @Test
    fun autoLumaGateRequiresStableCandidateAndKeepsSettleLatency() {
        val gate = AutoLumaGate()
        val base = solidSignature(20)
        assertFalse(gate.observe(base, 0, 700))
        assertFalse(gate.observe(base, 400, 700))
        assertTrue(gate.observe(base, 800, 700))

        // New dialogue line: first sighting is only a candidate.
        val changed = solidSignature(200)
        assertFalse(gate.observe(changed, 1600, 700))
        // Confirmed at 2000; settle counts from first sighting (1600).
        assertFalse(gate.observe(changed, 2000, 700))
        assertTrue(gate.observe(changed, 2400, 700))
    }

    @Test
    fun autoLumaGateIgnoresTransientFrameAndContinuousAnimation() {
        val gate = AutoLumaGate()
        val base = solidSignature(20)
        assertFalse(gate.observe(base, 0, 700))
        assertTrue(gate.observe(base, 800, 700))

        // A one-frame flash is discarded when the original scene returns.
        assertFalse(gate.observe(solidSignature(220), 1200, 700))
        assertFalse(gate.observe(base, 1600, 700))
        assertFalse(gate.observe(base, 2400, 700))

        // Alternating animation never presents the same candidate twice.
        val gate2 = AutoLumaGate()
        assertFalse(gate2.observe(base, 0, 700))
        var t = 1200L
        for (value in intArrayOf(60, 180, 60, 180, 60, 180)) {
            assertFalse(gate2.observe(solidSignature(value), t, 700))
            t += 400
        }
    }

    @Test
    fun triggerQueueKeepsManualAndAutoTriggersApart() {
        val queue = TriggerQueue()
        assertEquals(TRIGGER_NONE, queue.consume(false))

        // A tap while busy is not lost while the busy guard is held.
        queue.requestAuto()
        assertEquals(TRIGGER_NONE, queue.consume(true))
        assertEquals(TRIGGER_AUTO, queue.consume(false))
        assertEquals(TRIGGER_NONE, queue.consume(false))

        // Manual beats a coincident auto trigger and is consumed exactly once.
        queue.requestAuto()
        queue.requestManual()
        assertEquals(TRIGGER_MANUAL, queue.consume(false))
        assertEquals(TRIGGER_NONE, queue.consume(false))

        queue.requestAuto()
        queue.clear()
        assertEquals(TRIGGER_NONE, queue.consume(false))

        // Turning Auto OFF clears any pending auto trigger without dropping a manual tap.
        queue.requestAuto()
        queue.clearAuto()
        assertEquals(TRIGGER_NONE, queue.consume(false))

        queue.requestManual()
        queue.requestAuto()
        queue.clearAuto()
        assertEquals(TRIGGER_MANUAL, queue.consume(false))
    }

    @Test
    fun autoLumaGateRebaselineDoesNotLoopOnStaticScreenButCatchesNextChange() {
        val gate = AutoLumaGate()
        val withOverlay = solidSignature(60)

        // After painting our own overlay, rebaseline adopts the updated screen
        // without firing another auto trigger no matter how long it stays static.
        gate.rebaseline()
        assertFalse(gate.observe(withOverlay, 0, 700))
        assertFalse(gate.observe(withOverlay, 400, 700))
        assertFalse(gate.observe(withOverlay, 1200, 700))
        assertFalse(gate.observe(withOverlay, 5000, 700))

        // A real dialogue change later still triggers once after settling.
        val nextDialogue = solidSignature(210)
        assertFalse(gate.observe(nextDialogue, 5400, 700))
        assertFalse(gate.observe(nextDialogue, 5800, 700))
        assertTrue(gate.observe(nextDialogue, 6200, 700))
        // And stays quiet again until another change arrives.
        assertFalse(gate.observe(nextDialogue, 8000, 700))
    }

    @Test
    fun autoLumaGateAcceptBaselineReplacesPreOverlayFrameWithoutTriggering() {
        val gate = AutoLumaGate()
        val preOverlay = solidSignature(30)
        val postOverlay = solidSignature(95)

        // Simulate compositor-delayed overlay frames arriving during the settle window.
        gate.rebaseline()
        gate.acceptBaseline(preOverlay, 10)
        gate.acceptBaseline(postOverlay, 60)

        // Once the window ends, the post-overlay scene stays completely quiet.
        assertFalse(gate.observe(postOverlay, 400, 700))
        assertFalse(gate.observe(postOverlay, 1500, 700))

        // Real next dialogue line still triggers normally.
        val nextLine = solidSignature(220)
        assertFalse(gate.observe(nextLine, 2000, 700))
        assertFalse(gate.observe(nextLine, 2400, 700))
        assertTrue(gate.observe(nextLine, 2800, 700))
    }

    @Test
    fun cropLumaSignatureAveragesTextStrokeAndIgnoresCursor() {
        val width = 160
        val height = 96
        fun frame(): ByteBuffer {
            val buffer = ByteBuffer.allocate(width * height * 4)
            for (i in 0 until width * height) {
                val offset = i * 4
                buffer.put(offset, 24)
                buffer.put(offset + 1, 24)
                buffer.put(offset + 2, 24)
                buffer.put(offset + 3, 255.toByte())
            }
            return buffer
        }
        fun paint(buffer: ByteBuffer, x: Int, y: Int, w: Int, h: Int, value: Byte) {
            for (py in y until y + h) {
                for (px in x until x + w) {
                    val offset = (py * width + px) * 4
                    buffer.put(offset, value)
                    buffer.put(offset + 1, value)
                    buffer.put(offset + 2, value)
                }
            }
        }
        fun signature(buffer: ByteBuffer): IntArray = sampleCropLumaSignature(
            width = width,
            height = height,
            buffer = buffer,
            rowStride = width * 4,
            pixelStride = 4,
            cropLeft = 0f,
            cropTop = 0f,
            cropRight = 1f,
            cropBottom = 1f,
        )

        val base = signature(frame())
        val textBuffer = frame()
        for (glyph in 0 until 3) {
            val gx = 20 + glyph * 14
            paint(textBuffer, gx, 40, 10, 2, 235.toByte())
            paint(textBuffer, gx, 48, 10, 2, 235.toByte())
            paint(textBuffer, gx, 40, 2, 10, 235.toByte())
        }
        assertTrue("a short text line must trigger", autoLumaDiffers(base, signature(textBuffer)))

        val cursorBuffer = frame()
        paint(cursorBuffer, 80, 48, 2, 4, 235.toByte())
        assertFalse("a cursor must stay below thresholds", autoLumaDiffers(base, signature(cursorBuffer)))
    }
}
