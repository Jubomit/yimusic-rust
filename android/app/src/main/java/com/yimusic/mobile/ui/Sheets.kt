package com.yimusic.mobile.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.filled.Close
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
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.player.Track
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val ROW_HEIGHT = 72.dp
private val SHEET = RoundedCornerShape(topStart = 30.dp, topEnd = 30.dp)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(model: AppModel, snackbar: SnackbarHostState) {
    val state = model.playerUi
    var saving by remember { mutableStateOf(false) }
    val rowPx = with(LocalDensity.current) { ROW_HEIGHT.toPx() }
    val list = rememberLazyListState(state.index)
    val scope = rememberCoroutineScope()
    val reorder = remember(state.queue) { Reorder(state.queue, list, model.player, scope) }
    ModalBottomSheet(onDismissRequest = { model.queueOpen = false }, shape = SHEET, containerColor = Yi.colors.slab, contentColor = Yi.colors.ink) {
        Row(Modifier.padding(start = 20.dp, end = 8.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Fila", style = MaterialTheme.typography.displaySmall)
                Text(if (state.queue.size == 1) "1 música" else "${state.queue.size} músicas", color = Yi.colors.soft)
            }
            if (model.signedIn) {
                IconButton(onClick = { saving = true }) { Icon(YiIcons.Save, "Salvar fila como playlist") }
            }
        }
        Box {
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
                                color = if (index == state.index) Yi.colors.pop else Yi.colors.ink,
                                fontWeight = if (index == state.index) FontWeight.Bold else FontWeight.Medium,
                            )
                        },
                        supportingContent = { Text(track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Yi.colors.soft) },
                        leadingContent = { Cover(track.artworkUrl, 52.dp) },
                        trailingContent = {
                            Row {
                                IconButton(onClick = { model.player.remove(index) }, enabled = !reorder.busy) { Icon(YiIcons.Close, "Remover", Modifier.size(20.dp), tint = Yi.colors.soft) }
                                Icon(
                                    YiIcons.Grip,
                                    "Arrastar para reordenar",
                                    Modifier
                                        .align(Alignment.CenterVertically)
                                        .size(44.dp)
                                        .padding(10.dp)
                                        .pointerInput(reorder, row.key) {
                                            detectDragGestures(
                                                onDragStart = { reorder.start(row, rowPx) },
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
                            containerColor = if (moving) Yi.colors.fill else Color.Transparent,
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
            // No alto: com o painel pela metade, o rodapé fica fora da tela.
            SnackbarHost(snackbar, Modifier.align(Alignment.TopCenter))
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
    private var dropping = false
    val offset = Animatable(0f)

    /** As posições da tela ainda não são as do player. */
    val busy: Boolean get() = dragged != null || order !== original

    private var distance = 0f

    fun start(row: QueueRow, rowPx: Float) {
        if (busy) return
        distance = 0f
        dragged = row.key
        scope.launch { offset.snapTo(0f) }
        scope.launch { scrollAtEdges(row, rowPx) }
    }

    /** Perto da borda a lista rola sozinha, tanto mais depressa quanto mais fundo o dedo entra nela. */
    private suspend fun scrollAtEdges(row: QueueRow, rowPx: Float) {
        while (dragged == row.key && !dropping) {
            withFrameNanos {}
            val layout = list.layoutInfo
            val item = layout.visibleItemsInfo.firstOrNull { it.key == row.key } ?: continue
            val top = item.offset + distance
            val above = layout.viewportStartOffset + rowPx / 2 - top
            val below = top + item.size - (layout.viewportEndOffset - rowPx / 2)
            val push = if (above > 0) -above else if (below > 0) below else continue
            val moved = list.scrollBy(push.coerceIn(-rowPx, rowPx) * 0.12f)
            // A linha fica sob o dedo enquanto as outras passam por ela.
            if (moved != 0f && !dropping) drag(row, moved, rowPx)
        }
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
        dropping = true
        scope.launch {
            offset.animateTo(0f, Motion.settle())
            val to = order.indexOfFirst { it.key == row.key }
            dragged = null
            dropping = false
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
    fun action(label: String, onClick: () -> Unit) = LineItem(label, onClick = onClick)

    // Aberto por inteiro e rolável: pela metade, "Baixar" ficava fora da tela.
    ModalBottomSheet(onDismissRequest = { model.menuTrack = null }, sheetState = sheet, shape = SHEET, containerColor = Yi.colors.slab, contentColor = Yi.colors.ink) {
        val scroll = if (choosing) Modifier else Modifier.verticalScroll(rememberScrollState())
        Column(Modifier.fillMaxWidth().testTag("trackMenu").ignoreTouches(closing).then(scroll).padding(bottom = 16.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Cover(track.artworkUrl, 60.dp, corner = 14.dp)
                Column(Modifier.weight(1f)) {
                    Text(track.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleLarge)
                    Text(track.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Yi.colors.dim)
                }
            }
            val library = (model.library as? Load.Ready)?.value
            if (choosing) {
                LazyColumn {
                    itemsIndexed(library.orEmpty()) { _, playlist ->
                        action(playlist.title) {
                            model.addToPlaylist(playlist, track)
                            close()
                        }
                    }
                }
                if (library == null) Text("Abra a Biblioteca para carregar suas playlists.", Modifier.padding(20.dp))
            } else {
                action("Tocar em seguida") {
                    model.player.playNext(track)
                    close()
                }
                action("Adicionar à fila") {
                    model.player.addToQueue(listOf(track))
                    close()
                }
                action("Iniciar rádio") {
                    model.startRadio(track)
                    close()
                }
                action(if (track.id in model.liked) "Descurtir" else "Curtir") {
                    model.toggleLike(track)
                    close()
                }
                if (model.signedIn) {
                    action("Adicionar à playlist") {
                        if (library == null) model.loadLibrary()
                        choosing = true
                    }
                }
                if (track.artistId.isNotEmpty()) {
                    action("Ir para o artista") {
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
