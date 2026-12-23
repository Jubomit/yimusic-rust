package com.yimusic.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.roundToInt
import kotlin.math.tanh
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

private const val END_GIVE = 0.2f
private const val PAGE_GIVE = 0.35f
private const val THROW_SECONDS = 0.11f
private const val THROW_LIMIT = 0.9f
private const val GRIP_REACH = 0.55f
private const val GRIP_STIFFNESS = 500f
private const val TAIL_RATE = 22f
private const val TAIL_LIMIT = 0.3f
private const val TAIL_REST = 0.001f

fun resistEnds(place: Float, last: Int): Float {
    val inside = place.coerceIn(0f, last.toFloat())
    return inside + END_GIVE * tanh((place - inside) / END_GIVE)
}

fun settleSlot(place: Float, velocity: Float, last: Int): Int =
    (place + (velocity * THROW_SECONDS).coerceIn(-THROW_LIMIT, THROW_LIMIT)).roundToInt().coerceIn(0, last)

class TabMotion(start: Int, private val last: Int, private val scope: CoroutineScope) {
    private val place = Animatable(start.toFloat())
    private val grip = Animatable(0f)
    private var finger = 0f
    private var velocity = 0f
    private var tail by mutableFloatStateOf(start.toFloat())
    private var reach by mutableStateOf(start..start)

    var touched by mutableStateOf(false)
        internal set
    var held by mutableStateOf(false)
        private set
    var releases by mutableIntStateOf(0)
        private set

    val shown: Float get() = resistEnds(place.value, last)

    val page: Float
        get() {
            val inside = shown.coerceIn(0f, last.toFloat())
            return inside + (shown - inside) * PAGE_GIVE
        }

    val stretch: Float get() = (tail - shown).coerceIn(-TAIL_LIMIT, TAIL_LIMIT)

    fun near(slot: Int): Float = (1 - abs(slot - shown)).coerceIn(0f, 1f)

    fun shows(slot: Int): Boolean = slot in reach && abs(slot - place.value) < 1f

    internal fun grab(at: Float) {
        held = true
        reach = 0..last
        finger = at
        val gap = place.value - at
        scope.launch {
            grip.snapTo(gap)
            if (abs(gap) > GRIP_REACH) grip.animateTo(0f, spring(stiffness = GRIP_STIFFNESS)) { follow() }
        }
    }

    internal fun drag(amount: Float): Float {
        finger += amount
        follow()
        return target()
    }

    private fun target() = resistEnds(finger + grip.value, last)

    private fun follow() {
        scope.launch { if (held) place.snapTo(target()) }
    }

    internal fun release(velocity: Float): Int {
        held = false
        this.velocity = velocity
        releases++
        return settleSlot(place.value, velocity, last)
    }

    suspend fun settle(slot: Int) {
        val thrown = velocity
        velocity = 0f
        reach = minOf(floor(place.value).toInt(), slot).coerceAtLeast(0)..maxOf(ceil(place.value).toInt(), slot).coerceAtMost(last)
        if (thrown != 0f) {
            place.animateTo(slot.toFloat(), Motion.toss(), thrown)
        } else {
            place.animateTo(slot.toFloat(), Motion.glide())
        }
    }

    suspend fun trail() {
        val still = currentCoroutineContext()[MotionDurationScale]?.scaleFactor == 0f
        snapshotFlow { tail != shown }.collectLatest { behind ->
            if (!behind) return@collectLatest
            var before = withFrameNanos { it }
            while (!still && abs(tail - shown) > TAIL_REST) {
                withFrameNanos { now ->
                    tail += (shown - tail) * (1 - exp(-TAIL_RATE * (now - before) / 1e9f))
                    before = now
                }
            }
            tail = shown
        }
    }
}

fun Modifier.dragTabs(tabs: TabMotion, slots: Int, onSeen: (Int) -> Unit, onCross: () -> Unit, onDrop: (Int) -> Unit) =
    pointerInput(tabs) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            tabs.touched = true
            try {
                do {
                    val event = awaitPointerEvent(PointerEventPass.Final)
                } while (event.changes.any { it.pressed })
            } finally {
                tabs.touched = false
            }
        }
    }.pointerInput(tabs) {
        val tracker = VelocityTracker()
        val seen = mutableSetOf<Int>()
        var near = 0
        fun slot() = size.width.toFloat() / slots
        detectHorizontalDragGestures(
            onDragStart = {
                tracker.resetTracking()
                seen.clear()
                near = tabs.shown.roundToInt()
                tabs.grab(it.x / slot() - 0.5f)
            },
            onDragEnd = { onDrop(tabs.release(tracker.calculateVelocity().x / slot())) },
            onDragCancel = { onDrop(tabs.release(0f)) },
        ) { change, amount ->
            tracker.addPointerInputChange(change)
            val at = tabs.drag(amount / slot())
            for (slot in floor(at).toInt()..ceil(at).toInt()) if (slot in 0 until slots && seen.add(slot)) onSeen(slot)
            if (at.roundToInt() != near) {
                near = at.roundToInt()
                onCross()
            }
        }
    }
