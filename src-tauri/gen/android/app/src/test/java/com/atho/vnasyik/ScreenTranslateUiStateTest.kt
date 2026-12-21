package com.atho.vnasyik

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
}
