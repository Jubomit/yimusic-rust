package com.yimusic.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
                IconButton(onClick = { model.player.play(tracks, shuffle = true) }) { Icon(Icons.Filled.Shuffle, "Aleatório") }
            }
        }
        if (tracks.isEmpty() && downloads.jobs.isEmpty()) {
            Centered("Nada baixado. Use \"Baixar\" no menu de uma música.")
            return@Column
        }
        Text(
            "${tracks.size} músicas · ${size(downloads.totalBytes)}",
            Modifier.padding(horizontal = 16.dp),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        LazyColumn(Modifier.testTag("downloads"), contentPadding = PaddingValues(bottom = 24.dp)) {
            items(downloads.jobs, key = { "job-${it.track.id}" }) { job ->
                ListItem(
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
                            IconButton(onClick = { downloads.add(listOf(job.track)) }) { Icon(Icons.Filled.Refresh, "Tentar de novo") }
                        } else {
                            IconButton(onClick = { downloads.cancel(job.track.id) }) { Icon(Icons.Filled.Close, "Cancelar") }
                        }
                    },
                )
            }
            itemsIndexed(tracks, key = { _, t -> t.id }) { index, track ->
                TrackRow(
                    track,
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
    ListItem(
        headlineContent = { Text(if (saved) "Remover download" else "Baixar") },
        leadingContent = { Icon(if (saved) Icons.Filled.Delete else Icons.Filled.Download, null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable {
            if (saved) downloads.remove(track.id) else downloads.add(listOf(track))
            close()
        },
    )
}
