package com.yimusic.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.player.Repeat

/** Arrastar para os lados troca de faixa. */
private fun Modifier.swipeTracks(player: PlayerControls) = pointerInput(player) {
    var total = 0f
    detectHorizontalDragGestures(
        onDragStart = { total = 0f },
        onDragEnd = {
            if (total < -120) player.next() else if (total > 120) player.previous()
        },
    ) { _, amount -> total += amount }
}

@Composable
fun MiniPlayer(model: AppModel) {
    val state = model.playerUi
    val track = state.track ?: return
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.testTag("mini").swipeTracks(model.player).clickable { model.nowPlayingOpen = true }) {
            LinearProgressIndicator(
                progress = { if (state.durationMs > 0) state.positionMs.toFloat() / state.durationMs else 0f },
                modifier = Modifier.fillMaxWidth().height(2.dp),
                drawStopIndicator = {},
                gapSize = 0.dp,
            )
            Row(Modifier.padding(start = 12.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(track.artworkUrl, 44.dp)
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(track.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        if (state.ad) "Anúncio do YouTube" else track.artist,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                PlayPause(state, model.player::toggle)
                IconButton(onClick = model.player::next) { Icon(Icons.Filled.SkipNext, "Próxima") }
            }
        }
    }
}

@Composable
private fun PlayPause(state: PlayerUi, toggle: () -> Unit) {
    IconButton(onClick = toggle) {
        if (state.buffering) {
            CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
        } else {
            Icon(if (state.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (state.playing) "Pausar" else "Tocar")
        }
    }
}

@Composable
fun NowPlaying(model: AppModel) {
    val state = model.playerUi
    val track = state.track ?: return
    var dragging by remember { mutableStateOf<Float?>(null) }
    var bars by remember { mutableStateOf(false) }
    Surface(Modifier.fillMaxSize().testTag("nowPlaying")) {
        Column(
            Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .safeDrawingPadding()
                .pointerInput(Unit) {
                    var total = 0f
                    detectVerticalDragGestures(
                        onDragStart = { total = 0f },
                        onDragEnd = { if (total > 200) model.nowPlayingOpen = false },
                    ) { _, amount -> total += amount }
                }
                .padding(horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { model.nowPlayingOpen = false }) { Icon(Icons.Filled.KeyboardArrowDown, "Fechar") }
                Text(
                    "Tocando agora",
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                IconButton(onClick = { model.menuTrack = track }) { Icon(Icons.Filled.MoreVert, "Opções") }
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().swipeTracks(model.player), contentAlignment = Alignment.Center) {
                if (bars) Visualizer(model.player) else Cover(track.artworkUrl, minOf(maxWidth, maxHeight))
            }
            Spacer(Modifier.height(16.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        track.title,
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        if (state.ad) "Anúncio do YouTube · a música vem em seguida" else track.artist,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.clickable(enabled = track.artistId.isNotEmpty()) {
                            model.open(Screen.Artist(track.artistId, track.artist))
                        },
                    )
                }
                val liked = track.id in model.liked
                IconButton(onClick = { model.toggleLike(track) }) {
                    Icon(
                        if (liked) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder,
                        if (liked) "Descurtir" else "Curtir",
                        tint = if (liked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                    )
                }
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
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(formatTime(position), style = MaterialTheme.typography.bodySmall)
                Text(formatTime(state.durationMs), style = MaterialTheme.typography.bodySmall)
            }
            Row(
                Modifier.fillMaxWidth().padding(vertical = 8.dp),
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
                FilledIconButton(onClick = model.player::toggle, Modifier.size(72.dp)) {
                    if (state.buffering) {
                        CircularProgressIndicator(color = MaterialTheme.colorScheme.onPrimary)
                    } else {
                        Icon(
                            if (state.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                            if (state.playing) "Pausar" else "Tocar",
                            Modifier.size(40.dp),
                        )
                    }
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
            Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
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
