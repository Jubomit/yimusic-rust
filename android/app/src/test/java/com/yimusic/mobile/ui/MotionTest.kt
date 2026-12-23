package com.yimusic.mobile.ui

import androidx.compose.ui.geometry.Rect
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
    fun abaEscolhidaSegueLugarEVelocidade() {
        assertEquals(2, settleSlot(2.4f, 0f, 3))
        assertEquals(3, settleSlot(2.6f, 0f, 3))
        assertEquals(1, settleSlot(1.8f, -6f, 3))
        assertEquals(2, settleSlot(1.2f, 100f, 3))
        assertEquals(0, settleSlot(0.1f, -50f, 3))
        assertEquals(3, settleSlot(3.2f, 50f, 3))
    }

    @Test
    fun pontasResistemSemPararDeUmaVez() {
        assertEquals(1.5f, resistEnds(1.5f, 3), 0f)
        assertTrue(resistEnds(3.1f, 3) > 3f)
        assertTrue(resistEnds(9f, 3) <= 3.2f)
        assertTrue(resistEnds(-9f, 3) >= -0.2f)
        assertEquals(0.5f, resistPull(0.5f), 0f)
        assertTrue(resistPull(3f) <= 1.05f)
        assertTrue(resistPull(-3f) >= -0.03f)
    }

    @Test
    fun pecasDoPlayerSaemDoMiniEChegamNoLugar() {
        val motion = PlayerMotion(false).apply {
            mini = Rect(12f, 600f, 348f, 668f)
            miniCover = Rect(20f, 608f, 72f, 660f)
            miniTitle = Rect(84f, 612f, 200f, 634f)
            miniArtist = Rect(84f, 634f, 180f, 654f)
            cover = Rect(0f, 0f, 360f, 410f)
            title = Rect(24f, 430f, 300f, 514f)
            artist = Rect(24f, 518f, 200f, 542f)
            miniPlay = Rect(242f, 610f, 290f, 658f)
            play = Rect(122f, 600f, 238f, 676f)
        }
        assertEquals(Rect(20f, 8f, 72f, 60f), motion.coverAt(0f))
        assertEquals(motion.cover, motion.coverAt(1f))
        assertEquals(84f, motion.textLeft(0f), 0.01f)
        assertEquals(34f, motion.titleBottom(0f), 0.01f)
        assertEquals(54f, motion.artistBottom(0f), 0.01f)
        assertEquals(24f, motion.textLeft(1f), 0.01f)
        assertEquals(0f, motion.ride(1f), 0.01f)
        assertEquals(542f, motion.artistBottom(1f), 0.01f)
        assertEquals(34f, motion.controlsCenter(0f), 0.01f)
        assertEquals(638f, motion.controlsCenter(1f), 0.01f)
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
