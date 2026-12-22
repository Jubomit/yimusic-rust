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
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.core.graphics.scale
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.player.Repeat
import com.yimusic.mobile.player.Track
import kotlinx.coroutines.launch

val MINI_HEIGHT = 68.dp

@Composable
fun MiniPlayer(model: AppModel, motion: PlayerMotion) {
    val state = model.playerUi
    if (state.track == null) return
    val swipe = rememberTrackSwipe(state, model.player)
    val fill = Yi.colors.fill
    Row(
        Modifier
            .testTag("mini")
            .onGloballyPositioned { motion.miniTop = it.positionInRoot().y }
            .fillMaxWidth()
            .height(MINI_HEIGHT)
            .clip(CircleShape)
            .background(Yi.colors.lift)
            // O fundo se enche conforme a música anda.
            .drawBehind { drawRect(fill, size = size.copy(width = size.width * state.fraction)) }
            .swipeTracks(swipe)
            .clickable { model.nowPlayingOpen = true }
            .padding(end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TrackPages(state, swipe, Modifier.weight(1f).clipToBounds()) { shown, current ->
            Row(Modifier.fillMaxWidth().padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                val place = if (current) Modifier.onGloballyPositioned { motion.miniCover = it.boundsInRoot() } else Modifier
                Cover(shown.artworkUrl, 52.dp, place, round = true)
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(shown.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                    Text(
                        if (current && state.ad) "Anúncio do YouTube" else shown.artist,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodySmall,
                        color = Yi.colors.soft,
                    )
                }
            }
        }
        IconButton(onClick = model.player::next) { Icon(YiIcons.Next, "Próxima") }
        PlayButton(state, model.player::toggle, DpSize(48.dp, 48.dp), 26.dp)
    }
}

/** Quanto da faixa já tocou, de 0 a 1. */
val PlayerUi.fraction: Float get() = if (durationMs > 0) (positionMs.toFloat() / durationMs).coerceIn(0f, 1f) else 0f

/** Botão principal: claro sobre a cor da capa, com o play da marca. */
@Composable
fun PlayButton(state: PlayerUi, toggle: () -> Unit, size: DpSize, glyph: Dp, modifier: Modifier = Modifier) {
    val touch = remember { MutableInteractionSource() }
    Box(
        modifier
            .pressScale(touch)
            .size(size)
            .clip(CircleShape)
            .background(Yi.colors.pop)
            .clickable(touch, ripple(color = Yi.colors.onPop), role = Role.Button, onClick = toggle),
        contentAlignment = Alignment.Center,
    ) { PlayPauseIcon(state, glyph) }
}

/** Encolhe sob o dedo e volta com mola. */
@Composable
private fun Modifier.pressScale(touch: MutableInteractionSource): Modifier {
    val pressed by touch.collectIsPressedAsState()
    val scale = animateFloatAsState(if (pressed) 0.94f else 1f, if (pressed) tween(90) else Motion.bouncy(), label = "toque")
    return graphicsLayer {
        scaleX = scale.value
        scaleY = scale.value
    }
}

private enum class PlayIcon { PLAY, PAUSE, WAIT }

@Composable
fun PlayPauseIcon(state: PlayerUi, size: Dp) {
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
            PlayIcon.WAIT -> CircularProgressIndicator(Modifier.size(size), color = Yi.colors.onPop, strokeWidth = size / 9)
            PlayIcon.PAUSE -> Icon(YiIcons.Pause, "Pausar", Modifier.size(size), tint = Yi.colors.onPop)
            PlayIcon.PLAY -> PlayGlyph(size, Yi.colors.onPop, Yi.colors.pop, Modifier.semantics { contentDescription = "Tocar" })
        }
    }
}

@Composable
fun LikeButton(liked: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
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
    IconButton(
        onClick = {
            touched = true
            onClick()
        },
        modifier,
    ) {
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
                if (it) YiIcons.HeartFull else YiIcons.Heart,
                if (it) "Descurtir" else "Curtir",
                Modifier.size(28.dp),
                tint = if (it) Yi.colors.heart else Yi.colors.ink,
            )
        }
    }
}

@Composable
fun NowPlaying(model: AppModel, motion: PlayerMotion) {
    val state = model.playerUi
    val track = state.track ?: return
    var bars by remember { mutableStateOf(false) }
    val swipe = rememberTrackSwipe(state, model.player)
    var panel by remember { mutableStateOf<LayoutCoordinates?>(null) }
    // O resto da tela só aparece quando a capa já cresceu um pouco.
    val reveal = Modifier.graphicsLayer { alpha = ((motion.progress.value - 0.35f) / 0.65f).coerceIn(0f, 1f) }
    // O gesto fica fora do painel, que anda com o dedo.
    Box(Modifier.fillMaxSize().pullToClose(model, motion)) {
        Box(
            Modifier
                .fillMaxSize()
                .testTag("nowPlaying")
                .graphicsLayer {
                    val p = motion.progress.value
                    translationY = (1 - p) * motion.closedTop(size.height)
                    alpha = (p / 0.2f).coerceIn(0f, 1f)
                }
                .onGloballyPositioned { panel = it }
                .background(Yi.colors.field)
                // O que está por baixo não recebe toques.
                .pointerInput(Unit) { detectTapGestures {} },
        ) {
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f).fillMaxWidth().swipeTracks(swipe), contentAlignment = Alignment.BottomCenter) {
                    if (bars) {
                        Box(reveal.padding(horizontal = 24.dp, vertical = 32.dp)) { Visualizer(model.player) }
                    } else {
                        TrackPages(
                            state,
                            swipe,
                            Modifier
                                .fillMaxSize()
                                .onGloballyPositioned { at -> panel?.let { motion.cover = it.localBoundingBoxOf(at, clipBounds = false) } }
                                .graphicsLayer { growFromMini(motion) },
                        ) { shown, _ -> Art(shown.artworkUrl, Modifier.fillMaxSize().dissolveBottom(0.6f to 1f, 1f to 0f)) }
                    }
                }
                Column(
                    Modifier
                        .fillMaxWidth()
                        .then(reveal)
                        .navigationBarsPadding()
                        .padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 16.dp),
                ) {
                    Row(verticalAlignment = Alignment.Bottom) {
                        AnimatedContent(
                            track,
                            Modifier.weight(1f),
                            transitionSpec = { fadeIn(tween(Motion.ENTER)) togetherWith fadeOut(Motion.fade()) using SizeTransform(clip = false) { _, _ -> snap() } },
                            contentKey = { it.id },
                            label = "título",
                        ) { shown -> Names(model, shown, state.ad) }
                        key(track.id) { LikeButton(track.id in model.liked, Modifier.offset(x = 10.dp)) { model.toggleLike(track) } }
                    }
                    Seek(state, model.player::seek)
                    Transport(state, model.player)
                    Row(Modifier.fillMaxWidth().offset(x = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                        UpNext(state, Modifier.weight(1f).offset(x = (-5).dp)) { model.queueOpen = true }
                        IconButton(onClick = model::openLyrics) { Icon(YiIcons.Quote, "Letra", Modifier.size(26.dp)) }
                        IconButton(onClick = { model.open(Screen.Equalizer) }) { Icon(YiIcons.Equalizer, "Equalizador", Modifier.size(26.dp)) }
                    }
                }
            }
            Box(reveal) { StatusScrim() }
            Row(Modifier.fillMaxWidth().then(reveal).safeDrawingPadding().padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                RoundButton(YiIcons.Down, "Fechar") { model.nowPlayingOpen = false }
                Spacer(Modifier.weight(1f))
                RoundButton(YiIcons.Bars, "Visualizador", on = bars) { bars = !bars }
                SleepButton(model)
                RoundButton(YiIcons.More, "Opções") { model.menuTrack = track }
            }
        }
    }
}

@Composable
private fun Names(model: AppModel, track: Track, ad: Boolean) {
    Column(Modifier.fillMaxWidth()) {
        Text(
            track.title,
            // Títulos do YouTube costumam ser longos: os que não cabem em destaque ficam menores.
            style = if (track.title.length <= 34) MaterialTheme.typography.displaySmall else MaterialTheme.typography.headlineSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            if (ad) "Anúncio do YouTube, a música vem em seguida" else track.artist,
            Modifier
                .padding(top = 4.dp)
                .clickable(enabled = track.artistId.isNotEmpty()) { model.open(Screen.Artist(track.artistId, track.artist)) },
            style = MaterialTheme.typography.bodyLarge,
            color = Yi.colors.soft,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun Seek(state: PlayerUi, seek: (Long) -> Unit) {
    var dragging by remember { mutableStateOf<Float?>(null) }
    val duration = state.durationMs.coerceAtLeast(1)
    BarSlider(
        dragging ?: state.fraction,
        { dragging = it },
        Modifier.padding(top = 10.dp).semantics { contentDescription = "Posição na música" },
        onDone = {
            dragging?.let { seek((it * duration).toLong()) }
            dragging = null
        },
    )
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        val style = MaterialTheme.typography.bodySmall.steady
        Text(formatTime(dragging?.let { (it * duration).toLong() } ?: state.positionMs), style = style, color = Yi.colors.soft)
        Text(formatTime(state.durationMs), style = style, color = Yi.colors.soft)
    }
}

@Composable
private fun Transport(state: PlayerUi, player: PlayerControls) {
    Row(
        Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 20.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RoundButton(YiIcons.Shuffle, "Aleatório", on = state.shuffle, clear = true, onClick = player::toggleShuffle)
        IconButton(onClick = player::previous, Modifier.size(56.dp)) { Icon(YiIcons.Previous, "Anterior", Modifier.size(34.dp)) }
        PlayButton(state, player::toggle, DpSize(116.dp, 76.dp), 46.dp)
        IconButton(onClick = player::next, Modifier.size(56.dp)) { Icon(YiIcons.Next, "Próxima", Modifier.size(34.dp)) }
        RoundButton(
            if (state.repeat == Repeat.ONE) YiIcons.RepeatOne else YiIcons.Repeat,
            "Repetir",
            on = state.repeat != Repeat.OFF,
            clear = true,
            onClick = player::cycleRepeat,
        )
    }
}

/** Ícone num círculo. `clear` só pinta o círculo quando está ligado. */
@Composable
fun RoundButton(icon: ImageVector, label: String, modifier: Modifier = Modifier, on: Boolean = false, clear: Boolean = false, onClick: () -> Unit) {
    val back = when {
        on -> Yi.colors.pop
        clear -> Color.Transparent
        else -> Yi.colors.field
    }
    Box(
        modifier.size(48.dp).clip(CircleShape).background(back).clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, label, tint = if (on) Yi.colors.onPop else Yi.colors.ink) }
}

/** A próxima faixa; tocar abre a fila. */
@Composable
private fun UpNext(state: PlayerUi, modifier: Modifier, onClick: () -> Unit) {
    val next = state.upNext
    Row(
        modifier
            .height(56.dp)
            .clip(RoundedCornerShape(16.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Fila" },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (next == null) {
            Icon(YiIcons.Queue, null)
            Text("Fila", style = MaterialTheme.typography.titleMedium)
        } else {
            Cover(next.artworkUrl, 44.dp, corner = 12.dp)
            Column(Modifier.weight(1f)) {
                Text("A seguir", style = MaterialTheme.typography.labelMedium, color = Yi.colors.soft)
                Text(next.title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
        RoundButton(YiIcons.Moon, "Timer de sono") { choosing = true }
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
    val color = Yi.colors.pop
    Canvas(Modifier.fillMaxWidth().height(220.dp).testTag("visualizer")) {
        val width = size.width / bins.size.coerceAtLeast(1)
        bins.forEachIndexed { i, value ->
            val height = size.height * value / 255f
            drawRoundRect(color, Offset(i * width + 1.dp.toPx(), size.height - height), Size(width - 2.dp.toPx(), height), CornerRadius(width / 3))
        }
    }
}
