package com.yimusic.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import com.yimusic.mobile.player.Track
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val ROW_HEIGHT = 64.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(model: AppModel) {
    val state = model.playerUi
    var saving by remember { mutableStateOf(false) }
    val rowPx = with(LocalDensity.current) { ROW_HEIGHT.toPx() }
    val list = rememberLazyListState(state.index)
    val scope = rememberCoroutineScope()
    val reorder = remember(state.queue) { Reorder(state.queue, list, model.player, scope) }
    ModalBottomSheet(onDismissRequest = { model.queueOpen = false }) {
        Row(Modifier.padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Fila (${state.queue.size})", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            if (model.signedIn) {
                IconButton(onClick = { saving = true }) { Icon(Icons.Filled.Save, "Salvar fila como playlist") }
            }
        }
        LazyColumn(Modifier.testTag("queue"), state = list) {
            items(reorder.order, key = { it.key }) { row ->
                val (_, index, track) = row
                val moving = reorder.dragged == row.key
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
                            IconButton(onClick = { model.player.remove(index) }, enabled = !reorder.busy) { Icon(Icons.Filled.Close, "Remover") }
                            Icon(
                                Icons.Filled.DragHandle,
                                "Arrastar para reordenar",
                                Modifier
                                    .align(Alignment.CenterVertically)
                                    .size(40.dp)
                                    .padding(8.dp)
                                    .pointerInput(reorder, row.key) {
                                        detectDragGestures(
                                            onDragStart = { reorder.start(row) },
                                            onDragEnd = { reorder.drop(row) },
                                            onDragCancel = { reorder.drop(row) },
                                        ) { change, amount ->
                                            change.consume()
                                            reorder.drag(row, amount.y, rowPx)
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
                        // A arrastada segue o dedo; as outras deslizam para abrir espaço.
                        .then(if (moving) Modifier.animateItem(placementSpec = null) else Modifier.animateItem(placementSpec = Motion.settle()))
                        .graphicsLayer {
                            translationY = if (moving) reorder.offset.value else 0f
                            shadowElevation = if (moving) 8.dp.toPx() else 0f
                        }
                        .clickable(enabled = !reorder.busy) { model.player.jumpTo(index) },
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

/** Uma linha da fila. `key` distingue a mesma faixa repetida; `index` é a posição no player. */
private data class QueueRow(val key: String, val index: Int, val track: Track)

/** Ordem mostrada enquanto se arrasta. O player só recebe a mudança quando o dedo solta. */
private class Reorder(
    queue: List<Track>,
    private val list: LazyListState,
    private val player: PlayerControls,
    private val scope: CoroutineScope,
) {
    private val original = run {
        val seen = HashMap<String, Int>()
        queue.mapIndexed { i, track -> QueueRow("${track.id}#${seen.merge(track.id, 1, Int::plus)}", i, track) }
    }
    var order by mutableStateOf(original)
        private set
    var dragged by mutableStateOf<String?>(null)
        private set
    val offset = Animatable(0f)

    /** As posições da tela ainda não são as do player. */
    val busy: Boolean get() = dragged != null || order !== original

    private var distance = 0f

    fun start(row: QueueRow) {
        if (busy) return
        distance = 0f
        dragged = row.key
        scope.launch { offset.snapTo(0f) }
    }

    fun drag(row: QueueRow, amount: Float, rowPx: Float) {
        if (dragged != row.key) return
        val at = order.indexOfFirst { it.key == row.key }
        distance = (distance + amount).coerceIn(-at * rowPx, (order.lastIndex - at) * rowPx)
        val to = (at + (distance / rowPx).roundToInt()).coerceIn(0, order.lastIndex)
        if (to != at) {
            // Sem isto a lista rola junto quando a primeira linha visível muda de lugar.
            list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
            order = order.toMutableList().apply { add(to, removeAt(at)) }
            distance -= (to - at) * rowPx
        }
        // Na mesma passada da troca, senão a linha pisca fora do dedo.
        val now = distance
        scope.launch(start = CoroutineStart.UNDISPATCHED) { offset.snapTo(now) }
    }

    fun drop(row: QueueRow) {
        if (dragged != row.key) return
        scope.launch {
            offset.animateTo(0f, Motion.settle())
            val to = order.indexOfFirst { it.key == row.key }
            dragged = null
            if (to == row.index) {
                order = original
                return@launch
            }
            player.move(row.index, to)
            // A fila nova traz outro `Reorder`. Se ela não vier, volta ao que o player tem.
            delay(1500)
            order = original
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
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    var closing by remember { mutableStateOf(false) }

    /** Desce o painel e só então sai da tela. */
    fun closeThen(after: () -> Unit) {
        if (closing) return
        closing = true
        scope.launch {
            try {
                sheet.hide()
            } finally {
                if (model.menuTrack === track) model.menuTrack = null
            }
            after()
        }
    }
    val close = { closeThen {} }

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
    ModalBottomSheet(onDismissRequest = { model.menuTrack = null }, sheetState = sheet) {
        val scroll = if (choosing) Modifier else Modifier.verticalScroll(rememberScrollState())
        Column(Modifier.fillMaxWidth().testTag("trackMenu").ignoreTouches(closing).then(scroll).padding(bottom = 16.dp)) {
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
                    action("Ir para o artista", Icons.Filled.Person) {
                        closeThen { model.open(Screen.Artist(track.artistId, track.artist)) }
                    }
                }
                extra(close)
            }
        }
    }
}

/** Enquanto o menu desce, um segundo toque não repete a ação. */
private fun Modifier.ignoreTouches(on: Boolean) = if (!on) this else pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
    }
}
