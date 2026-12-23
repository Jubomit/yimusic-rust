package com.yimusic.mobile.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PaletteTest {
    private fun contrast(a: Color, b: Color): Float {
        val (dark, light) = listOf(a.luminance(), b.luminance()).sorted()
        return (light + 0.05f) / (dark + 0.05f)
    }

    /** Qualquer capa, em qualquer tema, deixa o texto legível (WCAG AA: 4,5). */
    @Test
    fun textoLegivelComQualquerCapa() {
        for (look in Look.entries) for (hue in 0 until 360 step 10) for (chroma in listOf(0.04f, 0.2f, 0.45f, 0.7f)) {
            val p = paletteOf(Seed(hue.toFloat(), chroma), look)
            fun check(name: String, text: Color, backs: List<Color>) = backs.forEach {
                assertTrue("$name $look matiz $hue força $chroma: ${contrast(text, it)}", contrast(text, it) >= 4.5f)
            }
            check("ink", p.ink, listOf(p.ground, p.slab, p.lift, p.fill, p.field))
            check("dim", p.dim, listOf(p.ground, p.slab))
            check("soft", p.soft, listOf(p.lift, p.fill, p.field))
            check("pop", p.pop, listOf(p.ground, p.slab, p.field))
            check("onPop", p.onPop, listOf(p.pop))
        }
    }

    @Test
    fun achaACorQueDomina() {
        val teal = 0xFF1F98A3.toInt()
        val red = 0xFFE5482F.toInt()
        val black = 0xFF000000.toInt()
        val seed = seedOf(IntArray(100) { if (it < 50) black else if (it < 85) teal else red })
        assertEquals(185f, seed.hue, 4f)
        assertTrue(seed.chroma > 0.5f)
    }

    @Test
    fun vermelhoNaDivisaDoCirculo() {
        val seed = seedOf(intArrayOf(0xFFE00010.toInt(), 0xFFE01000.toInt()))
        assertTrue("${seed.hue}", seed.hue < 5f || seed.hue > 355f)
    }

    @Test
    fun capaCinzaFicaNeutra() {
        assertTrue(seedOf(IntArray(64) { 0xFF808080.toInt() }).chroma < 0.1f)
    }

    @Test
    fun porDoSolIgnoraACapa() {
        assertEquals(seedFor("sunset", null), seedFor("sunset", Seed(200f, 0.5f)))
        assertEquals(Seed(200f, 0.5f), seedFor("dark", Seed(200f, 0.5f)))
    }
}
