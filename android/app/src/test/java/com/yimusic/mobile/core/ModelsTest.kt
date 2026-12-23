package com.yimusic.mobile.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsTest {
    @Test
    fun leBuscaNoFormatoDoNucleo() {
        val r = parseSearch(
            """{"tracks":[{"id":"BSTsnWoslP4","title":"T","artist":"A","duration":201.0,"cover":"https://i.ytimg.com/x.jpg","artists":[{"name":"A","id":"UC1"}]},{"title":"sem id"}],
                "playlists":[{"id":"PL1","title":"P","browse_id":"VLPL1"}],"artists":[{"name":"N","id":"UC2"}]}""",
        )
        assertEquals(1, r.tracks.size)
        assertEquals(201_000, r.tracks[0].durationMs)
        assertEquals("UC1", r.tracks[0].artistId)
        assertEquals("PL1", r.playlists[0].id)
        assertEquals("N", r.artists[0].title)
        assertTrue(r.videos.isEmpty())
    }

    @Test
    fun capaForaDeHttpsEContaDesconectada() {
        assertNull(parseTrack(org.json.JSONObject("""{"id":"x","cover":"http://a/b.jpg"}"""))!!.artworkUrl)
        val a = parseAccount("""{"is_connected":false,"reason":"no-session","message":"","account":null}""")
        assertEquals("", a.name)
    }

    @Test
    fun leLetraSincronizada() {
        val l = parseLyrics("""{"synced":true,"lines":[{"time":1.5,"text":"oi"}]}""")
        assertEquals(LyricLine(1500, "oi"), l.lines.single())
    }
}
