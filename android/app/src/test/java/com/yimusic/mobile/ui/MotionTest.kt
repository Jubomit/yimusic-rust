package com.yimusic.mobile.ui

import com.yimusic.mobile.player.Track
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

    @Test
    fun formaDoPainelTerminaNaMetadeDoCaminho() {
        assertEquals(0f, morph(0f), 0f)
        assertEquals(0.5f, morph(0.25f), 0.001f)
        assertEquals(1f, morph(0.5f), 0f)
        assertEquals(1f, morph(1f), 0f)
    }

    @Test
    fun chaveDaCapaSegueAFaixaSemRepetir() {
        val a = Track("aaaaaa")
        val b = Track("bbbbbb")
        val c = Track("cccccc")
        // Avançar de A para B: as duas capas mudam de lugar com a mesma chave.
        assertEquals(pageKey(1, b, a, null), pageKey(0, b, b, a))
        assertEquals(pageKey(0, a, a, null), pageKey(-1, a, b, a))
        // Fila de duas repetindo, ou "anterior" que recomeça a própria faixa: nenhuma chave dobra.
        fun keys(left: Track?, now: Track, right: Track?) = listOf(-1 to left, 0 to now, 1 to right).map { (slot, t) -> pageKey(slot, t, now, left) }
        listOf(keys(b, a, b), keys(a, a, b), keys(a, a, a), keys(null, a, null), keys(b, a, c)).forEach { assertEquals(3, it.toSet().size) }
    }
}
