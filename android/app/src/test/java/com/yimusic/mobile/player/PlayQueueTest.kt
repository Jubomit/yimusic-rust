package com.yimusic.mobile.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayQueueTest {
    private fun tracks(vararg ids: String) = ids.map { Track(it) }
    private fun queue(vararg ids: String, start: Int = 0) = PlayQueue().apply { set(tracks(*ids), start) }
    private fun PlayQueue.ids() = entries.map { it.track.id }

    @Test
    fun trocaDeFaixaNoFim() {
        val q = queue("aaaaaa", "bbbbbb")
        assertEquals(1, q.indexAfterEnd(Repeat.OFF))
        q.jumpTo(1)
        assertNull(q.indexAfterEnd(Repeat.OFF))
        assertEquals(0, q.indexAfterEnd(Repeat.ALL))
        assertEquals(1, q.indexAfterEnd(Repeat.ONE))
        assertNull(PlayQueue().indexAfterEnd(Repeat.ALL))
    }

    @Test
    fun recusaIdInvalido() {
        assertEquals(listOf("aaaaaa"), queue("a&list=x", "aaaaaa", "../etc/passwd", "").ids())
    }

    @Test
    fun faixaRepetidaTemChavePropria() {
        val q = queue("aaaaaa", "aaaaaa")
        assertEquals(2, q.entries.map { it.key }.toSet().size)
    }

    @Test
    fun inserirERemoverMantemAAtual() {
        val q = queue("aaaaaa", "bbbbbb", "cccccc", start = 1)
        q.add(0, tracks("dddddd"))
        assertEquals("bbbbbb", q.current?.track?.id)
        assertTrue(!q.remove(0, 1))
        assertEquals("bbbbbb", q.current?.track?.id)
        assertTrue(q.remove(1, 2))
        assertEquals("cccccc", q.current?.track?.id)
    }

    @Test
    fun moverMantemAAtual() {
        val q = queue("aaaaaa", "bbbbbb", "cccccc", start = 0)
        q.move(0, 1, 2)
        assertEquals(listOf("bbbbbb", "cccccc", "aaaaaa"), q.ids())
        assertEquals(2, q.index)
    }
}
