package com.yimusic.mobile.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    @Test
    fun aleatorioMantemAAtualEVoltaAOrdem() {
        val q = queue("aaaaaa", "bbbbbb", "cccccc", "dddddd", "eeeeee", start = 1)
        q.setShuffle(true, kotlin.random.Random(7))
        assertEquals("bbbbbb", q.current?.track?.id)
        assertEquals(listOf("aaaaaa", "bbbbbb"), q.ids().take(2))
        q.add(q.entries.size, tracks("ffffff"))
        q.jumpTo(3)
        val playing = q.current?.track?.id
        q.setShuffle(false)
        assertEquals(listOf("aaaaaa", "bbbbbb", "cccccc", "dddddd", "eeeeee", "ffffff"), q.ids())
        assertEquals(playing, q.current?.track?.id)
    }

    @Test
    fun filaNovaComAleatorioLigadoTocaTodas() {
        val ids = arrayOf("aaaaaa", "bbbbbb", "cccccc", "dddddd", "eeeeee")
        val q = queue("zzzzzz")
        q.setShuffle(true)
        q.set(tracks(*ids), 3)
        assertEquals("dddddd", q.current?.track?.id)
        assertEquals(0, q.index)
        assertEquals(ids.toSet(), q.ids().toSet())
        q.setShuffle(false)
        assertEquals(ids.toList(), q.ids())
        assertEquals(3, q.index)
    }

    /** O núcleo apaga `session.json` ao gravar preferências; a fila não pode ir junto. */
    @Test
    fun filaNaoDependeDoArquivoDoNucleo() {
        val dir = java.nio.file.Files.createTempDirectory("fila").toFile()
        try {
            val saved = SavedQueue(tracks("aaaaaa", "bbbbbb"), 1, 42, Repeat.ALL)
            val core = java.io.File(dir, "session.json")
            core.writeText(saved.toJson())
            val store = QueueStore(dir)
            assertEquals("fila de versões antigas", saved, store.load())
            store.save(saved.copy(index = 0))
            core.delete()
            assertEquals(saved.copy(index = 0), store.load())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun filaSalvaVoltaIgual() {
        val saved = SavedQueue(listOf(Track("aaaaaa", "T", "A", "https://x/y.jpg", 1000, "Al", "UC1")), 0, 42, Repeat.ALL)
        assertEquals(saved, SavedQueue.parse(saved.toJson()))
        assertNull(SavedQueue.parse("lixo"))
        assertEquals(0, SavedQueue.parse("""{"index":9,"tracks":[{"id":"../x"}]}""")!!.tracks.size)
    }

    @Test
    fun versaoMudaComAFilaENaoComAFaixa() {
        val q = PlayQueue()
        val seen = mutableSetOf(q.version)
        q.set(listOf(Track("aaaaaa"), Track("bbbbbb"), Track("cccccc")), 0)
        assertTrue(seen.add(q.version))
        q.add(3, listOf(Track("dddddd")))
        assertTrue(seen.add(q.version))
        q.move(0, 1, 2)
        assertTrue(seen.add(q.version))
        q.setShuffle(true)
        assertTrue(seen.add(q.version))
        q.remove(0, 1)
        assertTrue(seen.add(q.version))
        q.jumpTo(1)
        assertFalse(seen.add(q.version))
    }
}
