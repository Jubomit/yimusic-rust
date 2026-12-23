package com.yimusic.mobile.player

import org.junit.Assert.assertEquals
import org.junit.Test

class CoverLoaderTest {
    @Test
    fun videoTentaVersoesMaioresAntes() {
        val base = "https://i.ytimg.com/vi/abcdef-1_23/"
        assertEquals(
            listOf("${base}maxresdefault.jpg", "${base}hq720.jpg", "${base}hqdefault.jpg"),
            coverCandidates("${base}hqdefault.jpg"),
        )
        val music = "https://lh3.googleusercontent.com/a=w544-h544-l90-rj"
        assertEquals(listOf(music), coverCandidates(music))
    }

    @Test
    fun recortaQuadradoSemFaixasPretas() {
        assertEquals(Triple(105, 45, 270), coverCrop(480, 360, video = true))
        assertEquals(Triple(280, 0, 720), coverCrop(1280, 720, video = true))
        assertEquals(Triple(0, 0, 544), coverCrop(544, 544, video = false))
    }
}
