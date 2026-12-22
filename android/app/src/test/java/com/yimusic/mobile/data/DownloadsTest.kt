package com.yimusic.mobile.data

import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.CaptureException
import com.yimusic.mobile.player.localGain
import com.yimusic.mobile.player.parsePoll
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class DownloadsTest {
    @Test
    fun leABibliotecaOffline() {
        val (tracks, total) = parseDownloads(
            """{"tracks":[{"id":"aaaaaa","title":"T","duration":200,"cover":"file:///x.jpg","bytes":10}],"totalBytes":10}""",
        )
        assertEquals(200_000, tracks.single().track.durationMs)
        assertEquals("file:///x.jpg", tracks.single().track.artworkUrl)
        assertEquals(10, total)
    }

    @Test
    fun coletaEsperaOsDadosEAvisaFaixaIndisponivel() {
        assertNull(parsePoll("null"))
        assertNull(parsePoll("""{"urls":[]}"""))
        assertEquals(listOf("u"), parsePoll("""{"urls":["u"],"meta":{"clens":[1]}}""")!!.urls)
        assertThrows(CaptureException::class.java) { parsePoll("""{"unplayable":"Removida"}""") }
    }

    @Test
    fun ganhoSoAtenua() {
        assertEquals(1f, localGain(AudioSettings(preamp = 6f), -20.0), 0.001f)
        assertEquals(0.501f, localGain(AudioSettings(), -8.0), 0.001f)
        assertEquals(1f, localGain(AudioSettings(normalize = false), -8.0), 0.001f)
    }
}
