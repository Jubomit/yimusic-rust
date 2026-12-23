package com.yimusic.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.player.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val PAGE_GAP = 24.dp

/** Resistência quando não há para onde ir. */
private const val RUBBER = 0.25f

/** De que lado entra a nova faixa: 1 = da direita (avançou), -1 = da esquerda (voltou). */
fun enterSide(before: PlayerUi, after: PlayerUi): Int = when {
    after.index == before.nextIndex && after.index != before.previousIndex -> 1
    after.index == before.previousIndex && after.index != before.nextIndex -> -1
    else -> if (after.index < before.index) -1 else 1
}

/** A faixa na tela. Trocar de faixa troca a página, que começa onde a vizinha já estava. */
class TrackPage internal constructor(start: Float, val velocity: Float, leaving: Track?, val side: Int) {
    val offset = Animatable(start)

    /** A faixa anterior, enquanto sai pelo lado oposto. */
    var leaving by mutableStateOf(leaving)
}

/** Arrastar para os lados troca de faixa, com a capa seguindo o dedo. */
class TrackSwipe internal constructor(private val player: PlayerControls, private val scope: CoroutineScope) {
    internal var ui = PlayerUi()
    internal var span = 0f
    internal var page = TrackPage(0f, 0f, null, 1)
        private set
    private var chosenSide: Int? = null
    private var job: Job? = null

    internal fun enter(next: PlayerUi): TrackPage {
        val before = ui
        val old = before.track
        val side = chosenSide ?: enterSide(before, next)
        chosenSide = null
        page = if (old == null || span == 0f || old.id == next.track?.id) {
            TrackPage(0f, 0f, null, side)
        } else {
            TrackPage(side * span + page.offset.value, page.offset.velocity, old, side)
        }
        ui = next
        return page
    }

    private fun canGo(distance: Float) = (if (distance < 0) ui.upNext else ui.before) != null

    internal fun drag(raw: Float) {
        job?.cancel()
        val page = page
        val target = (if (canGo(raw)) raw else raw * RUBBER).coerceIn(-span, span)
        scope.launch { page.offset.snapTo(target) }
    }

    internal fun drop(raw: Float, velocity: Float, complete: Boolean) {
        val page = page
        val moves = complete && canGo(raw)
        job = scope.launch {
            if (complete) {
                if (moves) chosenSide = if (raw < 0) 1 else -1
                if (raw < 0) player.next() else player.previous()
            }
            if (moves) {
                page.offset.animateTo(if (raw < 0) -span else span, Motion.settle(), velocity)
                val target = if (raw < 0) ui.upNext else ui.before
                if (page === this@TrackSwipe.page && target?.id == ui.track?.id) {
                    // Só voltou ao começo: a página ao lado é a mesma capa.
                    page.offset.snapTo(0f)
                    chosenSide = null
                    return@launch
                }
                // O player não trocou (sem rede, fila acabou): a faixa volta para o lugar.
                delay(1500)
                if (page === this@TrackSwipe.page) chosenSide = null
            }
            page.offset.animateTo(0f, Motion.settle())
        }
    }
}

@Composable
fun rememberTrackSwipe(state: PlayerUi, player: PlayerControls): TrackSwipe {
    val scope = rememberCoroutineScope()
    val swipe = remember(player) { TrackSwipe(player, scope) }
    val page = remember(swipe, state.index, state.track?.id) { swipe.enter(state) }
    SideEffect { swipe.ui = state }
    LaunchedEffect(page) {
        try {
            page.offset.animateTo(0f, Motion.settle(), page.velocity)
        } finally {
            page.leaving = null
        }
    }
    return swipe
}

fun Modifier.swipeTracks(swipe: TrackSwipe) = pointerInput(swipe) {
    var raw = 0f
    val tracker = VelocityTracker()
    detectHorizontalDragGestures(
        onDragStart = {
            raw = swipe.page.offset.value
            tracker.resetTracking()
        },
        onDragEnd = {
            val velocity = tracker.calculateVelocity().x
            val complete = completesGesture(raw, velocity, Motion.SWIPE_DISTANCE.toPx(), Motion.FLING_VELOCITY.toPx())
            swipe.drop(raw, velocity, complete)
        },
        onDragCancel = { swipe.drop(raw, 0f, false) },
    ) { change, amount ->
        tracker.addPointerInputChange(change)
        raw += amount
        swipe.drag(raw)
    }
}

/** A faixa atual com as vizinhas ao lado. As vizinhas só aparecem durante o movimento. */
@Composable
fun TrackPages(state: PlayerUi, swipe: TrackSwipe, modifier: Modifier = Modifier, content: @Composable (Track, current: Boolean) -> Unit) {
    val track = state.track ?: return
    val page = swipe.page
    val left = page.leaving?.takeIf { page.side > 0 } ?: state.before
    val right = page.leaving?.takeIf { page.side < 0 } ?: state.upNext
    val gap = with(LocalDensity.current) { PAGE_GAP.toPx() }
    Box(modifier.onSizeChanged { swipe.span = it.width + gap }, contentAlignment = Alignment.Center) {
        for ((slot, shown) in listOf(-1 to left, 0 to track, 1 to right)) {
            // A chave acompanha a faixa: ao virar a atual, a capa já carregada só muda de lugar.
            // Fica direto no laço: dentro de um `if`, o Compose recriaria a capa a cada troca.
            key(pageKey(slot, shown, track, left)) {
                if (shown != null) {
                    Box(
                        Modifier
                            .graphicsLayer {
                                val offset = page.offset.value
                                translationX = offset + slot * swipe.span
                                alpha = if (slot == 0 || offset != 0f) 1f else 0f
                            }
                            .then(if (slot == 0) Modifier else Modifier.clearAndSetSemantics {}),
                        contentAlignment = Alignment.Center,
                    ) { content(shown, slot == 0) }
                }
            }
        }
    }
}

/** A mesma faixa pode ser vizinha de si mesma (fila curta repetindo): só uma fica com a chave dela. */
internal fun pageKey(slot: Int, shown: Track?, track: Track, left: Track?): Any = when {
    slot == 0 -> track.id
    shown == null || shown.id == track.id || (slot == 1 && shown.id == left?.id) -> slot
    else -> shown.id
}
