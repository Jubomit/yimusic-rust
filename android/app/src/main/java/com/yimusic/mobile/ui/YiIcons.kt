package com.yimusic.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.scale
import com.yimusic.mobile.player.Repeat

/** Ícones do app: traço único, pontas redondas. */
object YiIcons {
    val Home = icon("M4 11.2 12 4.5l8 6.7V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z")
    val Search = icon("M4.5 11a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0-13 0M16 16l4.5 4.5")
    val Library = icon("M4 6.500h10M4 11.500h7M4 16.500h4.500M11.900 16.800a2.400 2.400 0 1 0 4.800 0a2.400 2.400 0 1 0-4.800 0M16.700 16.800V7.200l3.500 1.400")
    val Download = icon("M12 4v11M7.500 10.500 12 15l4.500-4.500M5 19.500h14")
    val Settings = icon("M4 7.500h9M18 7.500h2M4 16.500h2M11 16.500h9M13 7.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M6 16.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0")
    val Back = icon("M14.500 5 8 12l6.500 7")
    val Down = icon("M5 9l7 6.500L19 9")
    val More = icon("M6 12h.01M12 12h.01M18 12h.01", width = 3f)
    val Heart = icon(HEART)
    val HeartFull = icon(HEART, filled = true)
    val Shuffle = icon("M4 7h3.200c4.600 0 5 10 9.600 10H20M4 17h3.200c1.500 0 2.500-1.100 3.200-2.500M13.400 9.500c.8-1.500 1.800-2.500 3.400-2.500H20M17.500 4.500 20 7l-2.500 2.500M17.500 14.500 20 17l-2.500 2.500")
    val Repeat = icon(REPEAT)
    val RepeatOne = icon("$REPEAT M11 10.800 12.300 10v4.200")
    val Next = icon("M6 6.200v11.600L15 12zM18 6v12", filled = true)
    val Previous = icon("M18 6.200v11.600L9 12zM6 6v12", filled = true)
    val Pause = icon("M8.500 6v12M15.500 6v12", width = 4f)
    val Close = icon("M6.500 6.500l11 11M17.500 6.500l-11 11")
    val Grip = icon("M5 9.500h14M5 14.500h14")
    val History = icon("M4.500 12a7.500 7.500 0 1 0 15 0a7.500 7.500 0 1 0-15 0M12 7.500V12l3 2")
    val Equalizer = icon("M6 4.500v15M12 4.500v15M18 4.500v15M4 14.500h4M10 8.500h4M16 12.500h4")
    val Bars = icon("M5 14v5M9.700 9v10M14.300 5v14M19 11v8", width = 2.6f)
    val Queue = icon("M4 6.500h16M4 12h16M4 17.500h9")
    /** Aspas: a letra da música. */
    val Quote = icon("M10 7c-3 .9-4.700 3-4.700 6v3.500H10V12H7.600M18.700 7c-3 .9-4.700 3-4.700 6v3.500h4.700V12h-2.400")
    val Moon = icon("M19.500 14.500A8 8 0 0 1 9.500 4.500a8 8 0 1 0 10 10z")
    val Retry = icon("M19 12a7 7 0 1 1-2.300-5.200M19 4v4h-4")
    val Save = icon("M4 6.500h12M4 12h8M4 17.500h6M17 12v7M13.500 15.500h7")
    val Note = icon("M9.500 17.500V6l9-2v11.500M4.500 17.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0M13.500 15.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0")
}

private const val HEART = "M12 19.500S4.500 15 4.500 9.600A4 4 0 0 1 12 7.800a4 4 0 0 1 7.500 1.800C19.500 15 12 19.500 12 19.500z"
private const val REPEAT = "M5 11V9.500A2.500 2.500 0 0 1 7.500 7H19M16.500 4.500 19 7l-2.500 2.500M19 13v1.500a2.500 2.500 0 0 1-2.500 2.500H5M7.500 19.500 5 17l2.500-2.500"

private fun icon(path: String, filled: Boolean = false, width: Float = 1.9f): ImageVector =
    ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(
            addPathNodes(path),
            // A cor vem do `tint` de quem usa.
            fill = if (filled) SolidColor(Color.Black) else null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = width,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        .build()

private val TRIANGLE = PathParser().parsePathString(
    "M20.500 16c0-2.300 2.500-3.700 4.400-2.500l24.500 15.800c1.800 1.200 1.800 3.800 0 5L24.900 50.100c-1.900 1.200-4.400-.2-4.400-2.500V16z",
).toPath()
private val LETTER = PathParser().parsePathString("M18.500 14.500 32.800 31.800V49M41.500 21.500 32.800 31.800").toPath()

/** O play da marca: triângulo cortado pelo Y. `cut` é a cor do que está atrás. */
@Composable
fun PlayGlyph(size: Dp, color: Color, cut: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(size)) {
        val unit = this.size.width / 44f
        withTransform({
            scale(unit, unit, Offset.Zero)
            translate(-13f, -10f)
        }) {
            drawPath(TRIANGLE, color)
            drawPath(LETTER, cut, style = Stroke(4.6f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

private val BRAND_RED = Color(0xFFE60032)

@Composable
fun Logo(size: Dp) {
    Box(
        Modifier.size(size).clip(RoundedCornerShape(size / 4)).background(BRAND_RED).semantics { contentDescription = "YiMusic" },
        contentAlignment = Alignment.Center,
    ) { PlayGlyph(size * 0.7f, Color.White, BRAND_RED) }
}
