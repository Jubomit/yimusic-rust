package com.yimusic.mobile.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.data.Downloads
import com.yimusic.mobile.data.JobStatus
import com.yimusic.mobile.player.Track

private fun size(bytes: Long) = if (bytes >= 1L shl 30) "%.1f GB".format(bytes / (1L shl 30).toDouble()) else "${bytes shr 20} MB"

@Composable
fun DownloadsScreen(model: AppModel, downloads: Downloads) {
    val tracks = downloads.library.map { it.track }
    Column(Modifier.fillMaxSize()) {
        Header("Downloads") {
            if (tracks.isNotEmpty()) {
                IconButton(onClick = { model.player.play(tracks, shuffle = true) }) { Icon(YiIcons.Shuffle, "Aleatório") }
            }
        }
        if (tracks.isEmpty() && downloads.jobs.isEmpty()) {
            Centered("Nenhuma música baixada. Abra as opções de uma faixa e toque em Baixar.")
            return@Column
        }
        Text(
            "${tracks.size} músicas, ${size(downloads.totalBytes)}. Tocam sem internet.",
            Modifier.padding(start = 20.dp, end = 20.dp, bottom = 8.dp),
            style = MaterialTheme.typography.bodySmall,
            color = Yi.colors.dim,
        )
        LazyColumn(Modifier.testTag("downloads"), rememberTabList(model, Tab.DOWNLOADS), contentPadding = endSpace()) {
            items(downloads.jobs, key = { "job-${it.track.id}" }) { job ->
                ListItem(
                    modifier = Modifier.animateItem(),
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    headlineContent = { Text(job.track.title, maxLines = 1) },
                    supportingContent = {
                        when (job.status) {
                            JobStatus.QUEUED -> Text("Na fila")
                            JobStatus.CAPTURING -> Column {
                                Text("Preparando...")
                                LinearProgressIndicator(Modifier.fillMaxWidth())
                            }
                            JobStatus.DOWNLOADING -> LinearProgressIndicator(
                                progress = { job.progress },
                                modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
                            )
                            JobStatus.ERROR -> Text(job.error, color = MaterialTheme.colorScheme.error)
                        }
                    },
                    trailingContent = {
                        if (job.status == JobStatus.ERROR) {
                            IconButton(onClick = { downloads.add(listOf(job.track)) }) { Icon(YiIcons.Retry, "Tentar de novo") }
                        } else {
                            IconButton(onClick = { downloads.cancel(job.track.id) }) { Icon(YiIcons.Close, "Cancelar") }
                        }
                    },
                )
            }
            itemsIndexed(tracks, key = { _, t -> t.id }) { index, track ->
                TrackRow(
                    track,
                    modifier = Modifier.animateItem(),
                    onClick = { model.player.play(tracks, index) },
                    onMenu = { model.menuTrack = track },
                    active = model.playerUi.track?.id == track.id,
                )
            }
        }
    }
}

/** Entrada do menu da faixa. */
@Composable
fun DownloadAction(downloads: Downloads, track: Track, close: () -> Unit) {
    val saved = downloads.has(track.id)
    LineItem(if (saved) "Remover download" else "Baixar") {
        if (saved) downloads.remove(track.id) else downloads.add(listOf(track))
        close()
    }
}
