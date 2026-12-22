package com.yimusic.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.automirrored.filled.PlaylistPlay
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.DragHandle
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Radio
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import com.yimusic.mobile.player.Track
import kotlin.math.roundToInt

private val ROW_HEIGHT = 64.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(model: AppModel) {
    val state = model.playerUi
    var dragFrom by remember { mutableStateOf<Int?>(null) }
    var dragOffset by remember { mutableFloatStateOf(0f) }
    var saving by remember { mutableStateOf(false) }
    val rowPx = with(LocalDensity.current) { ROW_HEIGHT.toPx() }
    ModalBottomSheet(onDismissRequest = { model.queueOpen = false }) {
        Row(Modifier.padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Fila (${state.queue.size})", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            if (model.signedIn) {
                IconButton(onClick = { saving = true }) { Icon(Icons.Filled.Save, "Salvar fila como playlist") }
            }
        }
        LazyColumn(Modifier.testTag("queue"), state = rememberLazyListState(state.index)) {
            itemsIndexed(state.queue) { index, track ->
                val moving = dragFrom == index
                ListItem(
                    headlineContent = {
                        Text(
                            track.title,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            color = if (index == state.index) MaterialTheme.colorScheme.primary else Color.Unspecified,
                        )
                    },
                    supportingContent = { Text(track.artist, maxLines = 1) },
                    leadingContent = { Cover(track.artworkUrl, 44.dp) },
                    trailingContent = {
                        Row {
                            IconButton(onClick = { model.player.remove(index) }) { Icon(Icons.Filled.Close, "Remover") }
                            Icon(
                                Icons.Filled.DragHandle,
                                "Arrastar para reordenar",
                                Modifier
                                    .align(Alignment.CenterVertically)
                                    .size(40.dp)
                                    .padding(8.dp)
                                    .pointerInput(index, state.queue.size) {
                                        detectDragGestures(
                                            onDragStart = {
                                                dragFrom = index
                                                dragOffset = 0f
                                            },
                                            onDragEnd = {
                                                val to = (index + (dragOffset / rowPx).roundToInt()).coerceIn(0, state.queue.lastIndex)
                                                if (to != index) model.player.move(index, to)
                                                dragFrom = null
                                            },
                                            onDragCancel = { dragFrom = null },
                                        ) { change, amount ->
                                            change.consume()
                                            dragOffset += amount.y
                                        }
                                    },
                            )
                        }
                    },
                    colors = ListItemDefaults.colors(
                        containerColor = if (moving) MaterialTheme.colorScheme.surfaceContainerHigh else Color.Transparent,
                    ),
                    modifier = Modifier
                        .height(ROW_HEIGHT)
                        .zIndex(if (moving) 1f else 0f)
                        .offset { IntOffset(0, if (moving) dragOffset.roundToInt() else 0) }
                        .clickable { model.player.jumpTo(index) },
                )
            }
        }
    }
    if (saving) {
        NameDialog("Salvar fila como playlist", onDismiss = { saving = false }) {
            saving = false
            model.saveQueueAsPlaylist(it)
        }
    }
}

@Composable
fun NameDialog(title: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var name by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(name, { name = it.take(150) }, singleLine = true, placeholder = { Text("Nome") }) },
        confirmButton = { TextButton(onClick = { onConfirm(name) }, enabled = name.isNotBlank()) { Text("Salvar") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancelar") } },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackMenu(model: AppModel, track: Track, extra: @Composable (() -> Unit) -> Unit = {}) {
    var choosing by remember { mutableStateOf(false) }
    val close = { model.menuTrack = null }

    @Composable
    fun action(label: String, icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit) {
        ListItem(
            headlineContent = { Text(label) },
            leadingContent = { Icon(icon, null) },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            modifier = Modifier.clickable(onClick = onClick),
        )
    }

    // Aberto por inteiro e rolável: pela metade, "Baixar" ficava fora da tela.
    ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        val scroll = if (choosing) Modifier else Modifier.verticalScroll(rememberScrollState())
        Column(Modifier.fillMaxWidth().testTag("trackMenu").then(scroll).padding(bottom = 16.dp)) {
            Text(
                "${track.title} · ${track.artist}",
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
            )
            val library = (model.library as? Load.Ready)?.value
            if (choosing) {
                LazyColumn {
                    itemsIndexed(library.orEmpty()) { _, playlist ->
                        action(playlist.title, Icons.AutoMirrored.Filled.PlaylistPlay) {
                            model.addToPlaylist(playlist, track)
                            close()
                        }
                    }
                }
                if (library == null) Text("Abra a Biblioteca para carregar suas playlists.", Modifier.padding(16.dp))
            } else {
                action("Tocar em seguida", Icons.AutoMirrored.Filled.PlaylistPlay) {
                    model.player.playNext(track)
                    close()
                }
                action("Adicionar à fila", Icons.AutoMirrored.Filled.QueueMusic) {
                    model.player.addToQueue(listOf(track))
                    close()
                }
                action("Iniciar rádio", Icons.Filled.Radio) {
                    model.startRadio(track)
                    close()
                }
                action(if (track.id in model.liked) "Descurtir" else "Curtir", Icons.Filled.Favorite) {
                    model.toggleLike(track)
                    close()
                }
                if (model.signedIn) {
                    action("Adicionar à playlist", Icons.AutoMirrored.Filled.PlaylistAdd) {
                        if (library == null) model.loadLibrary()
                        choosing = true
                    }
                }
                if (track.artistId.isNotEmpty()) {
                    action("Ir para o artista", Icons.Filled.Person) { model.open(Screen.Artist(track.artistId, track.artist)) }
                }
                extra(close)
            }
        }
    }
}
