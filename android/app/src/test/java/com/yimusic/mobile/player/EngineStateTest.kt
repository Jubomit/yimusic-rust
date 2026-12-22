package com.yimusic.mobile.player

import androidx.media3.common.Player
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EngineStateTest {
    @Test
    fun leOEstadoDoPreload() {
        val s = EngineState.parse("""{"videoId":"BSTsnWoslP4","playing":true,"currentTime":12.5,"duration":200,"ended":false}""")!!
        assertEquals(12_500, s.positionMs)
        assertEquals(200_000, s.durationMs)
        assertTrue(s.playing)
    }

    @Test
    fun descartaValoresRuins() {
        val s = EngineState.parse("""{"videoId":"id ruim","currentTime":-3,"duration":"x"}""")!!
        assertEquals("", s.videoId)
        assertEquals(0, s.positionMs)
        assertEquals(0, s.durationMs)
        assertNull(EngineState.parse("nao e json"))
    }

    /** O Media3 só aceita erro com o player parado; fora disso `getState` lança e o app fecha. */
    @Test
    fun comErroOPlayerFicaParado() {
        for (ended in listOf(false, true)) {
            for (loading in listOf(false, true)) {
                assertEquals(Player.STATE_IDLE, playbackState(true, true, true, ended, loading))
            }
        }
        assertEquals(Player.STATE_READY, playbackState(true, true, false, false, false))
    }

    @Test
    fun separaPausaDeForaDaVoltaDoAnuncio() {
        val tocando = EngineState(playing = true, positionMs = 40_000, durationMs = 200_000)
        assertTrue(isExternalPause(tocando, tocando.copy(playing = false, positionMs = 40_200)))
        assertFalse(isExternalPause(tocando.copy(ad = true), EngineState(durationMs = 281_000)))
        assertFalse(isExternalPause(tocando, EngineState(durationMs = 281_000)))
        assertFalse(isExternalPause(tocando, tocando.copy(playing = false, buffering = true)))
    }
}
