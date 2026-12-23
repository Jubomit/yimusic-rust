package com.yimusic.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import kotlin.math.abs
import kotlin.math.tanh

/**
 * Tempos e molas do app inteiro. A saída é sempre mais curta que a entrada.
 * "Remover animações" do Android já zera tudo isto: o Compose respeita a escala do sistema.
 */
object Motion {
    const val ENTER = 280
    const val EXIT = 180
    const val FADE = 160

    /** Voltar uma tela: um pouco mais curto que entrar. */
    const val BACK = 240

    /** O app inteiro muda de cor quando a capa muda. */
    const val COLOR = 500

    /** Para o que segue o dedo: aceita a velocidade do gesto e não passa do ponto. */
    fun <T> settle(): FiniteAnimationSpec<T> = spring(Spring.DampingRatioNoBouncy, 420f)
    fun glide(): FiniteAnimationSpec<Float> = spring(Spring.DampingRatioNoBouncy, 380f, FINE)
    fun toss(): FiniteAnimationSpec<Float> = spring(0.82f, 380f, FINE)
    fun player(open: Boolean, thrown: Boolean): FiniteAnimationSpec<Float> =
        spring(if (thrown) 0.88f else Spring.DampingRatioNoBouncy, if (open) 380f else 513f, FINE)
    fun <T> bouncy(): FiniteAnimationSpec<T> = spring(0.4f, Spring.StiffnessMediumLow)
    fun <T> press(): FiniteAnimationSpec<T> = spring(0.6f, Spring.StiffnessMedium)
    fun <T> fade(): FiniteAnimationSpec<T> = tween(FADE)

    /** Telas que deslizam: saem do lugar depressa e pousam devagar. */
    fun <T> slide(millis: Int): FiniteAnimationSpec<T> = tween(millis, easing = CubicBezierEasing(0.2f, 0f, 0f, 1f))

    /** Gesto curto e rápido vale tanto quanto um longo e lento. */
    val SWIPE_DISTANCE = 96.dp
    val PULL_DISTANCE = 140.dp
    val FLING_VELOCITY = 600.dp
}

private const val FINE = 0.0005f
private const val OVER_PULL = 0.05f
private const val UNDER_PULL = 0.03f

fun ramp(x: Float, from: Float, to: Float): Float {
    val t = ((x - from) / (to - from)).coerceIn(0f, 1f)
    return t * t * (3 - 2 * t)
}

fun resistPull(progress: Float): Float = when {
    progress > 1f -> 1 + OVER_PULL * tanh((progress - 1) / OVER_PULL)
    progress < 0f -> UNDER_PULL * tanh(progress / UNDER_PULL)
    else -> progress
}

/** O gesto deve completar? Um arremesso no sentido contrário desiste, mesmo depois da distância. */
fun completesGesture(distance: Float, velocity: Float, minDistance: Float, minVelocity: Float): Boolean = when {
    abs(velocity) >= minVelocity -> distance != 0f && velocity > 0 == distance > 0
    else -> abs(distance) >= minDistance
}

/** Abertura do player: 0 = só o mini player, 1 = tela cheia. */
class PlayerMotion(open: Boolean) {
    val progress = Animatable(if (open) 1f else 0f)

    /** O mini player e a capa dele, na janela; capa grande, dentro do painel. */
    var miniCover by mutableStateOf(Rect.Zero)
    var mini by mutableStateOf(Rect.Zero)
    var cover by mutableStateOf(Rect.Zero)

    var miniTitle by mutableStateOf(Rect.Zero)
    var miniArtist by mutableStateOf(Rect.Zero)
    var miniPrevious by mutableStateOf(Rect.Zero)
    var miniPlay by mutableStateOf(Rect.Zero)
    var miniNext by mutableStateOf(Rect.Zero)
    var title by mutableStateOf(Rect.Zero)
    var artist by mutableStateOf(Rect.Zero)
    var previous by mutableStateOf(Rect.Zero)
    var play by mutableStateOf(Rect.Zero)
    var next by mutableStateOf(Rect.Zero)

    val ready: Boolean get() = !cover.isEmpty && !miniCover.isEmpty && title != Rect.Zero && play != Rect.Zero && previous != Rect.Zero && next != Rect.Zero

    val shown: Float get() = progress.value.coerceIn(0f, 1f)

    fun coverAt(p: Float): Rect {
        val grown = ramp(p, 0f, 1f)
        val size = Size(lerp(miniCover.width, cover.width, grown), lerp(miniCover.height, cover.height, grown))
        val left = lerp(miniCover.left, cover.center.x - size.width / 2, ramp(p, 0.22f, 0.7f))
        return Rect(Offset(left, lerp(miniCover.top - mini.top, cover.top, grown)), size)
    }

    fun textLeft(p: Float): Float =
        lerp(coverAt(p).right + miniTitle.left - miniCover.right, title.left, ramp(p, 0.15f, 0.38f))

    private fun titleBelow(p: Float) = coverAt(p).bottom + (title.bottom - cover.bottom) * lerp(0.4f, 1f, ramp(p, 0f, 1f))

    fun titleBottom(p: Float): Float = lerp(miniTitle.bottom - mini.top, titleBelow(p), ramp(p, 0.03f, 0.24f))

    fun artistBottom(p: Float): Float {
        val below = titleBelow(p) + (artist.bottom - title.bottom) * lerp(0.7f, 1f, ramp(p, 0f, 1f))
        return lerp(miniArtist.bottom - mini.top, below, ramp(p, 0.03f, 0.24f))
    }

    fun controlsMoved(p: Float): Float = ramp(p, 0f, 0.5f)

    fun controlsAside(p: Float): Float = ramp(p, 0.22f, 0.65f)

    fun controlsCenter(p: Float): Float {
        val top = lerp(miniPlay.top - mini.top, play.top + ride(p), controlsMoved(p))
        return top + lerp(miniPlay.height, play.height, controlsAside(p)) / 2
    }

    fun ride(p: Float): Float = titleBottom(p) - title.bottom

    /** Cada soltura do dedo reinicia a mola, mesmo quando o destino não mudou. */
    var releases by mutableIntStateOf(0)
        private set
    var velocity = 0f
        private set

    fun release(velocity: Float) {
        this.velocity = velocity
        releases++
    }

    fun takeVelocity() = velocity.also { velocity = 0f }
}

/** Quanto a pílula do mini player já virou tela, de 0 a 1. */
fun morph(progress: Float): Float = ramp(progress, 0f, 0.5f)
