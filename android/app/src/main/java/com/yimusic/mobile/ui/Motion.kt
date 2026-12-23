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
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import kotlin.math.abs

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
    fun <T> leave(): FiniteAnimationSpec<T> = spring(Spring.DampingRatioNoBouncy, 700f)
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

/** O gesto deve completar? Um arremesso no sentido contrário desiste, mesmo depois da distância. */
fun completesGesture(distance: Float, velocity: Float, minDistance: Float, minVelocity: Float): Boolean = when {
    abs(velocity) >= minVelocity -> distance != 0f && velocity > 0 == distance > 0
    else -> abs(distance) >= minDistance
}

/** Abertura do player: 0 = só o mini player, 1 = tela cheia. */
class PlayerMotion(open: Boolean) {
    val progress = Animatable(if (open) 1f else 0f).apply { updateBounds(0f, 1f) }

    /** O mini player e a capa dele, na janela; capa grande, dentro do painel. */
    var miniCover by mutableStateOf(Rect.Zero)
    var mini by mutableStateOf(Rect.Zero)
    var cover by mutableStateOf(Rect.Zero)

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

/**
 * Quanto a pílula do mini player já virou tela, de 0 a 1. Termina na metade do caminho:
 * dali para cima o painel sobe (ou desce com o dedo) inteiro, com a capa de borda a borda.
 */
fun morph(progress: Float): Float {
    val t = (progress / 0.5f).coerceIn(0f, 1f)
    return t * t * (3 - 2 * t)
}
