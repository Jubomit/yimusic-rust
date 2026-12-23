package com.yimusic.mobile.ui

import android.app.Activity
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import com.yimusic.mobile.R
import kotlin.math.roundToInt

enum class Look { DARK, BLACK, LIGHT }

/** Cores do app, todas do mesmo matiz. */
data class Palette(
    /** Fundo das telas. */
    val ground: Color,
    /** Peças sobre o fundo: barra flutuante, campos, painéis. */
    val slab: Color,
    val lift: Color,
    /** Parte já tocada no mini player. */
    val fill: Color,
    /** Fundo do "Tocando agora", da letra e da fila. */
    val field: Color,
    val ink: Color,
    /** Texto secundário sobre `ground` e `slab`; `soft` é o que vale sobre `lift`, `fill` e `field`. */
    val dim: Color,
    val soft: Color,
    /** Botão principal e o que está em cima dele. */
    val pop: Color,
    val onPop: Color,
    val heart: Color,
    val light: Boolean,
)

/** Claridade fixa e só o matiz livre: assim nenhuma capa deixa o texto ilegível. */
fun paletteOf(seed: Seed, look: Look): Palette {
    val (h, c) = seed
    fun tone(strength: Float, lightness: Float) = Color.hsl(h.coerceIn(0f, 360f), strength.coerceIn(0f, 1f), lightness)
    // Texto e botão não ficam mais coloridos que a capa.
    fun tint(most: Float, lightness: Float) = tone(minOf(most, c * 1.6f), lightness)
    if (look == Look.LIGHT) {
        return Palette(
            ground = tone(c * 0.5f, 0.95f), slab = tone(c * 0.5f, 0.88f), lift = tone(c * 0.5f, 0.82f),
            fill = tone(c * 0.6f, 0.74f), field = tone(c * 0.6f, 0.89f),
            ink = tint(0.6f, 0.10f), dim = tint(0.28f, 0.29f), soft = tint(0.35f, 0.22f),
            pop = tint(0.65f, 0.20f), onPop = tint(0.6f, 0.96f), heart = Color(0xFFC4002B), light = true,
        )
    }
    val black = look == Look.BLACK
    return Palette(
        ground = if (black) Color.Black else tone(c * 0.75f, 0.09f),
        slab = if (black) tone(c * 0.35f, 0.11f) else tone(c * 0.7f, 0.16f),
        lift = tone(c * 0.7f, if (black) 0.17f else 0.20f),
        fill = tone(c * 0.75f, if (black) 0.25f else 0.26f),
        field = if (black) Color.Black else tone(c * 0.85f, 0.135f),
        ink = tint(0.5f, 0.96f), dim = tint(0.24f, 0.73f), soft = tint(0.4f, 0.85f),
        pop = tint(0.9f, 0.87f), onPop = tint(0.7f, 0.12f), heart = Color(0xFFFF5A76), light = false,
    )
}

private fun mix(a: Palette, b: Palette, t: Float) = if (t >= 1f) b else Palette(
    lerp(a.ground, b.ground, t), lerp(a.slab, b.slab, t), lerp(a.lift, b.lift, t), lerp(a.fill, b.fill, t),
    lerp(a.field, b.field, t), lerp(a.ink, b.ink, t), lerp(a.dim, b.dim, t), lerp(a.soft, b.soft, t),
    lerp(a.pop, b.pop, t), lerp(a.onPop, b.onPop, t), lerp(a.heart, b.heart, t), b.light,
)

private val LocalPalette = compositionLocalOf { paletteOf(BRAND_SEED, Look.DARK) }

object Yi {
    val colors: Palette @Composable @ReadOnlyComposable get() = LocalPalette.current
}

/** O tema "Pôr do sol" é o único que não segue a capa. */
private val SUNSET_SEED = Seed(18f, 0.7f)

fun lookOf(theme: String, systemDark: Boolean): Look = when (theme) {
    "light" -> Look.LIGHT
    "oled" -> Look.BLACK
    "dark", "sunset" -> Look.DARK
    else -> if (systemDark) Look.DARK else Look.LIGHT
}

fun seedFor(theme: String, cover: Seed?): Seed = if (theme == "sunset") SUNSET_SEED else cover ?: BRAND_SEED

private fun scheme(p: Palette): ColorScheme = (if (p.light) lightColorScheme() else darkColorScheme()).copy(
    primary = p.pop, onPrimary = p.onPop, primaryContainer = p.fill, onPrimaryContainer = p.ink,
    secondary = p.pop, onSecondary = p.onPop, secondaryContainer = p.fill, onSecondaryContainer = p.ink,
    tertiary = p.pop, onTertiary = p.onPop,
    background = p.ground, onBackground = p.ink, surface = p.ground, onSurface = p.ink,
    surfaceVariant = p.slab, onSurfaceVariant = p.dim, surfaceTint = p.slab,
    surfaceContainerLowest = p.ground, surfaceContainerLow = p.slab, surfaceContainer = p.slab,
    surfaceContainerHigh = p.slab, surfaceContainerHighest = p.lift,
    inverseSurface = p.pop, inverseOnSurface = p.onPop, inversePrimary = p.onPop,
    outline = p.dim, outlineVariant = p.lift,
)

@OptIn(ExperimentalTextApi::class)
private val HOST = FontFamily(
    listOf(400, 500, 600, 700).map {
        Font(R.font.host_grotesk, FontWeight(it), variationSettings = FontVariation.Settings(FontVariation.weight(it)))
    },
)

private val TYPE = Typography().run {
    fun TextStyle.host() = copy(fontFamily = HOST, letterSpacing = 0.sp)
    Typography(
        displayLarge.host(), displayMedium.host(),
        // Nome da tela, da música, da playlist.
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.Bold, fontSize = 40.sp, lineHeight = 42.sp, letterSpacing = (-0.04).em),
        // Linha da letra.
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.Bold, fontSize = 32.sp, lineHeight = 37.sp, letterSpacing = (-0.035).em),
        headlineMedium.host(),
        // Título de seção.
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.SemiBold, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-0.02).em),
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.SemiBold, fontSize = 19.sp, lineHeight = 24.sp, letterSpacing = (-0.02).em),
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, lineHeight = 22.sp),
        titleSmall.host(),
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.Medium, fontSize = 17.sp, lineHeight = 24.sp),
        TextStyle(fontFamily = HOST, fontSize = 16.sp, lineHeight = 24.sp),
        TextStyle(fontFamily = HOST, fontSize = 14.sp, lineHeight = 20.sp),
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, lineHeight = 20.sp),
        TextStyle(fontFamily = HOST, fontWeight = FontWeight.SemiBold, fontSize = 12.sp, lineHeight = 16.sp),
        labelSmall.host(),
    )
}

/** Algarismos de largura igual: o tempo não treme enquanto a música anda. */
val TextStyle.steady get() = copy(fontFeatureSettings = "tnum")

private const val COLOR_STEPS = 16f

/** `coverUrl` é a capa que está tocando: dela sai a cor do app inteiro. */
@Composable
fun YiTheme(theme: String, coverUrl: String? = null, content: @Composable () -> Unit) {
    val target = paletteOf(seedFor(theme, rememberSeed(coverUrl)), lookOf(theme, isSystemInDarkTheme()))
    var from by remember { mutableStateOf(target) }
    var to by remember { mutableStateOf(target) }
    val step = remember { Animatable(1f) }
    // Cada passo redesenha o app inteiro, bem na hora em que a capa desliza: 16 passos bastam para o olho.
    val part by remember { derivedStateOf { (step.value * COLOR_STEPS).roundToInt() / COLOR_STEPS } }
    val shown = remember(from, to, part) { mix(from, to, part) }
    val latest by rememberUpdatedState(shown)
    LaunchedEffect(target) {
        if (target == to) return@LaunchedEffect
        from = latest
        to = target
        step.snapTo(0f)
        step.animateTo(1f, tween(Motion.COLOR))
    }
    val view = LocalView.current
    LaunchedEffect(view, target.light) {
        val window = (view.context as? Activity)?.window ?: return@LaunchedEffect
        WindowCompat.getInsetsController(window, view).run {
            isAppearanceLightStatusBars = target.light
            isAppearanceLightNavigationBars = target.light
        }
    }
    CompositionLocalProvider(LocalPalette provides shown) {
        MaterialTheme(colorScheme = scheme(shown), typography = TYPE, content = content)
    }
}
