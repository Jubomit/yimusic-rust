package com.yimusic.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.core.LyricLine

/** Índice da linha cantada em `positionMs` (-1 antes da primeira). */
fun activeLine(lines: List<LyricLine>, positionMs: Long): Int = lines.indexOfLast { it.timeMs <= positionMs }

@Composable
fun LyricsScreen(model: AppModel) {
    Surface(Modifier.fillMaxSize().testTag("lyrics")) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            Header(model.playerUi.track?.title ?: "Letra", onBack = { model.lyricsOpen = false })
            Loaded(model.lyrics, model::openLyrics) { lyrics ->
                if (lyrics.lines.isEmpty()) {
                    Centered("Letra não encontrada.")
                    return@Loaded
                }
                val active = if (lyrics.synced) activeLine(lyrics.lines, model.playerUi.positionMs) else -1
                val list = rememberLazyListState()
                LaunchedEffect(active) {
                    if (active >= 0) list.animateScrollToItem((active - 2).coerceAtLeast(0))
                }
                LazyColumn(state = list, contentPadding = PaddingValues(bottom = 200.dp)) {
                    itemsIndexed(lyrics.lines) { i, line ->
                        Text(
                            line.text.ifEmpty { "♪" },
                            Modifier
                                .fillMaxWidth()
                                .clickable(enabled = lyrics.synced) { model.player.seek(line.timeMs) }
                                .padding(horizontal = 24.dp, vertical = 10.dp),
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = if (i == active) FontWeight.Bold else FontWeight.Normal,
                            color = if (i == active || !lyrics.synced) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}
