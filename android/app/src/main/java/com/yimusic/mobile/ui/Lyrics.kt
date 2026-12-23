package com.yimusic.mobile.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.core.graphics.scale
import com.yimusic.mobile.core.LyricLine
import kotlinx.coroutines.delay

/** Índice da linha cantada em `positionMs` (-1 antes da primeira). */
fun activeLine(lines: List<LyricLine>, positionMs: Long): Int = lines.indexOfLast { it.timeMs <= positionMs }

/** Tempo sem tocar na letra até ela voltar a acompanhar a música. */
private const val READING_MS = 3_000L

/** A posição chega a cada meio segundo; entre uma e outra, a troca de linha é marcada para a hora certa. */
@Composable
private fun rememberActiveLine(lines: List<LyricLine>, model: AppModel): Int {
    val state = model.playerUi
    var active by remember(lines) { mutableIntStateOf(activeLine(lines, state.positionMs)) }
    LaunchedEffect(lines, state.positionMs, state.playing, model.audio.rate) {
        active = activeLine(lines, state.positionMs)
        var at = state.positionMs
        while (state.playing) {
            val next = lines.getOrNull(active + 1) ?: break
            delay(((next.timeMs - at) / model.audio.rate).toLong())
            at = next.timeMs
            active++
        }
    }
    return active
}

@Composable
fun LyricsScreen(model: AppModel) {
    Surface(Modifier.fillMaxSize().testTag("lyrics"), color = Yi.colors.field, contentColor = Yi.colors.ink) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            LyricsHeader(model)
            Loaded(model.lyrics, model::openLyrics, { LyricsSkeleton() }) { lyrics ->
                if (lyrics.lines.isEmpty()) {
                    Centered("Letra não encontrada.")
                    return@Loaded
                }
                val active = if (lyrics.synced) rememberActiveLine(lyrics.lines, model) else -1
                // Já abre na linha cantada, sem atravessar a letra inteira.
                val list = rememberLazyListState(active.coerceAtLeast(0))
                val touched by list.interactionSource.collectIsDraggedAsState()
                var follow by remember { mutableStateOf(true) }
                LaunchedEffect(touched) {
                    if (touched) {
                        follow = false
                    } else if (!follow) {
                        // Quem está lendo outro trecho não é puxado de volta na linha seguinte.
                        delay(READING_MS)
                        follow = true
                    }
                }
                LaunchedEffect(active, follow) {
                    if (active >= 0 && follow) list.animateScrollToItem(active, -(list.layoutInfo.viewportSize.height * 0.28f).toInt())
                }
                LazyColumn(state = list, contentPadding = PaddingValues(bottom = 480.dp)) {
                    itemsIndexed(lyrics.lines) { i, line ->
                        val sung = i == active || !lyrics.synced
                        val color = animateColorAsState(
                            if (sung) Yi.colors.ink else Yi.colors.ink.copy(alpha = 0.55f),
                            tween(Motion.ENTER),
                            label = "cor",
                        )
                        // O peso é fixo e a escala não mede de novo: nenhuma linha quebra ao ser cantada.
                        val scale = animateFloatAsState(if (sung) 1f else 0.92f, Motion.settle(), label = "tamanho")
                        BasicText(
                            line.text.ifEmpty { "♪" },
                            Modifier
                                .fillMaxWidth()
                                .clickable(enabled = lyrics.synced) {
                                    follow = true
                                    model.player.seek(line.timeMs)
                                }
                                .padding(horizontal = 24.dp, vertical = if (lyrics.synced) 14.dp else 6.dp)
                                .graphicsLayer {
                                    scaleX = scale.value
                                    scaleY = scale.value
                                    transformOrigin = TransformOrigin(0f, 0.5f)
                                },
                            style = if (lyrics.synced) MaterialTheme.typography.headlineLarge else MaterialTheme.typography.titleLarge,
                            color = { color.value },
                        )
                    }
                }
            }
        }
    }
}

/** A faixa que está tocando, com o botão de pausa à mão. */
@Composable
private fun LyricsHeader(model: AppModel) {
    val state = model.playerUi
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 8.dp, bottom = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SwapArt(state.track?.artworkUrl, Modifier.size(48.dp).clip(RoundedCornerShape(12.dp)))
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(state.track?.title ?: "Letra", style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(state.track?.artist.orEmpty(), style = MaterialTheme.typography.bodySmall, color = Yi.colors.soft, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        PlayButton(state, model.player::toggle, DpSize(48.dp, 48.dp), 26.dp)
        IconButton(onClick = { model.lyricsOpen = false }) { Icon(YiIcons.Down, "Voltar") }
    }
}
