package com.yimusic.mobile.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.Crossfade
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.yimusic.mobile.player.Repeat
import kotlinx.coroutines.launch

@Composable
fun MiniPlayer(model: AppModel, motion: PlayerMotion) {
    val state = model.playerUi
    val track = state.track ?: return
    val swipe = rememberTrackSwipe(state, model.player)
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(
            Modifier
                .testTag("mini")
                .onGloballyPositioned { motion.miniTop = it.positionInRoot().y }
                .swipeTracks(swipe)
                .clickable { model.nowPlayingOpen = true },
        ) {
            LinearProgressIndicator(
                progress = { if (state.durationMs > 0) state.positionMs.toFloat() / state.durationMs else 0f },
                modifier = Modifier.fillMaxWidth().height(2.dp),
                drawStopIndicator = {},
                gapSize = 0.dp,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                TrackPages(state, swipe, Modifier.weight(1f).clipToBounds()) { shown, current ->
                    Row(
                        Modifier.fillMaxWidth().padding(start = 12.dp, top = 8.dp, bottom = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val place = if (current) Modifier.onGloballyPositioned { motion.miniCover = it.boundsInRoot() } else Modifier
                        Cover(shown.artworkUrl, 44.dp, place)
                        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                            Text(shown.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                if (current && state.ad) "Anúncio do YouTube" else shown.artist,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                PlayPause(state, model.player::toggle)
                IconButton(onClick = model.player::next) { Icon(Icons.Filled.SkipNext, "Próxima") }
            }
        }
    }
}

@Composable
private fun PlayPause(state: PlayerUi, toggle: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    IconButton(onClick = toggle, Modifier.pressScale(touch), interactionSource = touch) {
        PlayPauseIcon(state, 24.dp, 24.dp, 2.dp, MaterialTheme.colorScheme.primary)
    }
}

/** Encolhe sob o dedo e volta com mola. */
@Composable
private fun Modifier.pressScale(touch: MutableInteractionSource): Modifier {
    val pressed by touch.collectIsPressedAsState()
    val scale = animateFloatAsState(if (pressed) 0.9f else 1f, if (pressed) tween(90) else Motion.bouncy(), label = "toque")
    return graphicsLayer {
        scaleX = scale.value
        scaleY = scale.value
    }
}

private enum class PlayIcon { PLAY, PAUSE, WAIT }

@Composable
private fun PlayPauseIcon(state: PlayerUi, size: Dp, waitSize: Dp, stroke: Dp, waitColor: Color) {
    val icon = when {
        state.buffering -> PlayIcon.WAIT
        state.playing -> PlayIcon.PAUSE
        else -> PlayIcon.PLAY
    }
    AnimatedContent(
        icon,
        transitionSpec = {
            (fadeIn(Motion.fade()) + scaleIn(Motion.settle(), initialScale = 0.6f)) togetherWith
                (fadeOut(tween(90)) + scaleOut(tween(90), targetScale = 0.6f)) using null
        },
        contentAlignment = Alignment.Center,
        label = "tocar",
    ) {
        when (it) {
            PlayIcon.WAIT -> CircularProgressIndicator(Modifier.size(waitSize), color = waitColor, strokeWidth = stroke)
            PlayIcon.PAUSE -> Icon(Icons.Filled.Pause, "Pausar", Modifier.size(size))
            PlayIcon.PLAY -> Icon(Icons.Filled.PlayArrow, "Tocar", Modifier.size(size))
        }
    }
}

@Composable
private fun LikeButton(liked: Boolean, onClick: () -> Unit) {
    val scale = remember { Animatable(1f) }
    // Só o toque da pessoa pula; curtidas que chegam da conta apenas mudam a cor.
    var touched by remember { mutableStateOf(false) }
    LaunchedEffect(liked) {
        if (liked && touched) {
            scale.snapTo(0.6f)
            scale.animateTo(1f, Motion.bouncy())
        } else {
            scale.snapTo(1f)
        }
    }
    IconButton(onClick = {
        touched = true
        onClick()
    }) {
        Crossfade(
            liked,
            Modifier.graphicsLayer {
                scaleX = scale.value
                scaleY = scale.value
            },
            animationSpec = tween(90),
            label = "curtir",
        ) {
            Icon(
                if (it) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder,
                if (it) "Descurtir" else "Curtir",
                tint = if (it) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

@Composable
fun NowPlaying(model: AppModel, motion: PlayerMotion) {
    val state = model.playerUi
    val track = state.track ?: return
    var dragging by remember { mutableStateOf<Float?>(null) }
    var bars by remember { mutableStateOf(false) }
    val swipe = rememberTrackSwipe(state, model.player)
    var panel by remember { mutableStateOf<LayoutCoordinates?>(null) }
    // O resto da tela só aparece quando a capa já cresceu um pouco.
    val reveal = Modifier.graphicsLayer { alpha = ((motion.progress.value - 0.35f) / 0.65f).coerceIn(0f, 1f) }
    // O gesto fica fora do painel, que anda com o dedo.
    Box(Modifier.fillMaxSize().pullToClose(model, motion)) {
        Surface(
            Modifier
                .fillMaxSize()
                .testTag("nowPlaying")
                .graphicsLayer {
                    val p = motion.progress.value
                    translationY = (1 - p) * motion.closedTop(size.height)
                    alpha = (p / 0.2f).coerceIn(0f, 1f)
                }
                .onGloballyPositioned { panel = it },
        ) {
            Column(
                Modifier
                    .fillMaxSize()
                    .background(MaterialTheme.colorScheme.background)
                    .safeDrawingPadding()
                    .padding(horizontal = 24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Row(Modifier.fillMaxWidth().then(reveal), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { model.nowPlayingOpen = false }) { Icon(Icons.Filled.KeyboardArrowDown, "Fechar") }
                    Text(
                        "Tocando agora",
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    IconButton(onClick = { model.menuTrack = track }) { Icon(Icons.Filled.MoreVert, "Opções") }
                }
                BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().swipeTracks(swipe), contentAlignment = Alignment.Center) {
                    val side = minOf(maxWidth, maxHeight)
                    if (bars) {
                        Box(reveal) { Visualizer(model.player) }
                    } else {
                        TrackPages(
                            state,
                            swipe,
                            Modifier
                                .fillMaxWidth()
                                .height(side)
                                .onGloballyPositioned { at -> panel?.let { motion.cover = it.localBoundingBoxOf(at, clipBounds = false) } }
                                .graphicsLayer { growFromMini(motion) },
                        ) { shown, _ -> Cover(shown.artworkUrl, side) }
                    }
                }
                Spacer(Modifier.height(16.dp))
                Row(Modifier.fillMaxWidth().then(reveal), verticalAlignment = Alignment.CenterVertically) {
                    AnimatedContent(
                        track,
                        Modifier.weight(1f),
                        transitionSpec = { fadeIn(tween(Motion.ENTER)) togetherWith fadeOut(Motion.fade()) using SizeTransform(clip = false) { _, _ -> snap() } },
                        contentKey = { it.id },
                        label = "título",
                    ) { shown ->
                        Column(Modifier.fillMaxWidth()) {
                            Text(
                                shown.title,
                                style = MaterialTheme.typography.titleLarge,
                                fontWeight = FontWeight.Bold,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                if (state.ad) "Anúncio do YouTube · a música vem em seguida" else shown.artist,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.clickable(enabled = shown.artistId.isNotEmpty()) {
                                    model.open(Screen.Artist(shown.artistId, shown.artist))
                                },
                            )
                        }
                    }
                    key(track.id) { LikeButton(track.id in model.liked) { model.toggleLike(track) } }
                }
                val duration = state.durationMs.coerceAtLeast(1)
                val position = dragging?.let { (it * duration).toLong() } ?: state.positionMs
                Slider(
                    value = dragging ?: (state.positionMs.toFloat() / duration).coerceIn(0f, 1f),
                    onValueChange = { dragging = it },
                    onValueChangeFinished = {
                        dragging?.let { model.player.seek((it * duration).toLong()) }
                        dragging = null
                    },
                    modifier = reveal,
                )
                Row(Modifier.fillMaxWidth().then(reveal), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(formatTime(position), style = MaterialTheme.typography.bodySmall)
                    Text(formatTime(state.durationMs), style = MaterialTheme.typography.bodySmall)
                }
                Row(
                    Modifier.fillMaxWidth().then(reveal).padding(vertical = 8.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val on = MaterialTheme.colorScheme.primary
                    val off = MaterialTheme.colorScheme.onSurfaceVariant
                    IconButton(onClick = model.player::toggleShuffle) {
                        Icon(Icons.Filled.Shuffle, "Aleatório", tint = if (state.shuffle) on else off)
                    }
                    IconButton(onClick = model.player::previous, Modifier.size(56.dp)) {
                        Icon(Icons.Filled.SkipPrevious, "Anterior", Modifier.size(36.dp))
                    }
                    val touch = remember { MutableInteractionSource() }
                    FilledIconButton(onClick = model.player::toggle, Modifier.size(72.dp).pressScale(touch), interactionSource = touch) {
                        PlayPauseIcon(state, 40.dp, 40.dp, 4.dp, MaterialTheme.colorScheme.onPrimary)
                    }
                    IconButton(onClick = model.player::next, Modifier.size(56.dp)) {
                        Icon(Icons.Filled.SkipNext, "Próxima", Modifier.size(36.dp))
                    }
                    IconButton(onClick = model.player::cycleRepeat) {
                        Icon(
                            if (state.repeat == Repeat.ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat,
                            "Repetir",
                            tint = if (state.repeat == Repeat.OFF) off else on,
                        )
                    }
                }
                Row(Modifier.fillMaxWidth().then(reveal).padding(bottom = 8.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                    IconButton(onClick = model::openLyrics) { Icon(Icons.Filled.Lyrics, "Letra") }
                    IconButton(onClick = { model.open(Screen.Equalizer) }) { Icon(Icons.Filled.GraphicEq, "Equalizador") }
                    IconButton(onClick = { bars = !bars }) {
                        Icon(Icons.Filled.BarChart, "Visualizador", tint = if (bars) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
                    }
                    SleepButton(model)
                    IconButton(onClick = { model.queueOpen = true }) { Icon(Icons.AutoMirrored.Filled.QueueMusic, "Fila") }
                }
                Box(Modifier)
            }
        }
    }
}

/** Onde o painel fica quando fechado: no topo do mini player. */
private fun PlayerMotion.closedTop(height: Float) = if (miniTop > 0f) miniTop else height

/** Leva a capa grande do lugar da pequena até o seu, junto com o painel que sobe. */
private fun GraphicsLayerScope.growFromMini(motion: PlayerMotion) {
    val p = motion.progress.value
    val from = motion.miniCover
    val to = motion.cover
    if (p == 1f || from.isEmpty || to.isEmpty) return
    val panelTop = (1 - p) * motion.miniTop
    val scale = lerp(from.height / to.height, 1f, p)
    scaleX = scale
    scaleY = scale
    translationX = lerp(from.center.x - to.center.x, 0f, p)
    translationY = lerp(from.center.y - to.center.y, 0f, p) - panelTop
}

/** Puxar para baixo leva a tela junto; soltar fecha ou devolve. */
@Composable
private fun Modifier.pullToClose(model: AppModel, motion: PlayerMotion): Modifier {
    val scope = rememberCoroutineScope()
    return pointerInput(motion) {
        var pulled = 0f
        val tracker = VelocityTracker()
        fun travel() = motion.closedTop(size.height.toFloat()).coerceAtLeast(1f)
        detectVerticalDragGestures(
            onDragStart = {
                pulled = (1 - motion.progress.value) * travel()
                tracker.resetTracking()
            },
            onDragEnd = {
                val velocity = tracker.calculateVelocity().y
                val closes = completesGesture(pulled, velocity, Motion.PULL_DISTANCE.toPx(), Motion.FLING_VELOCITY.toPx())
                model.nowPlayingOpen = !closes
                motion.release(-velocity / travel())
            },
            onDragCancel = { motion.release(0f) },
        ) { change, amount ->
            tracker.addPointerInputChange(change)
            pulled = (pulled + amount).coerceAtLeast(0f)
            scope.launch { motion.progress.snapTo(1 - pulled / travel()) }
        }
    }
}

@Composable
private fun SleepButton(model: AppModel) {
    var choosing by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { choosing = true }) { Icon(Icons.Filled.Bedtime, "Timer de sono") }
        DropdownMenu(expanded = choosing, onDismissRequest = { choosing = false }) {
            listOf(0 to "Desligado", 15 to "15 minutos", 30 to "30 minutos", 60 to "1 hora", -1 to "Fim da faixa")
                .forEach { (minutes, label) ->
                    DropdownMenuItem(
                        text = { Text(label) },
                        onClick = {
                            choosing = false
                            model.player.setSleep(minutes)
                            model.message = if (minutes == 0) "Timer desligado" else "Timer de sono: $label"
                        },
                    )
                }
        }
    }
}

/** Barras do espectro; não há dados para faixas baixadas. */
@Composable
private fun Visualizer(player: PlayerControls) {
    var bins by remember { mutableStateOf(IntArray(32)) }
    DisposableEffect(player) {
        player.visualize { bins = it }
        onDispose { player.visualize(null) }
    }
    val color = MaterialTheme.colorScheme.primary
    Canvas(Modifier.fillMaxWidth().height(180.dp).testTag("visualizer")) {
        val width = size.width / bins.size.coerceAtLeast(1)
        bins.forEachIndexed { i, value ->
            val height = size.height * value / 255f
            drawRect(color, Offset(i * width + 1, size.height - height), Size(width - 2, height))
        }
    }
}
