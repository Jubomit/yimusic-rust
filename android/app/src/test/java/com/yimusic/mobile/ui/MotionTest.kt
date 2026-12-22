package com.yimusic.mobile.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MotionTest {
    @Test
    fun gestoCompletaPorDistanciaOuVelocidade() {
        assertTrue(completesGesture(-120f, 0f, 100f, 600f))
        assertFalse(completesGesture(50f, 100f, 100f, 600f))
        assertTrue(completesGesture(50f, 900f, 100f, 600f))
    }

    @Test
    fun arremessoContrarioDesiste() {
        assertFalse(completesGesture(300f, -900f, 100f, 600f))
        assertFalse(completesGesture(0f, 900f, 100f, 600f))
    }

    @Test
    fun ladoDeEntradaSegueAFila() {
        val meio = PlayerUi(index = 1, nextIndex = 2, previousIndex = 0)
        assertEquals(1, enterSide(meio, PlayerUi(index = 2)))
        assertEquals(-1, enterSide(meio, PlayerUi(index = 0)))
        // Repetir tudo: da última volta à primeira, mas avançando.
        assertEquals(1, enterSide(PlayerUi(index = 3, nextIndex = 0, previousIndex = 2), PlayerUi(index = 0)))
        assertEquals(-1, enterSide(PlayerUi(index = 5, nextIndex = 6, previousIndex = 4), PlayerUi(index = 1)))
    }
}
