package com.yimusic.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.player.Track
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs

/** Partes que dependem do Android (login, downloads) entram por aqui. */
class AppSlots(
    val onSignIn: () -> Unit = {},
    val version: String = "",
    val downloads: @Composable () -> Unit = { Centered("Downloads chegam em breve.") },
    val trackActions: @Composable (close: () -> Unit, track: com.yimusic.mobile.player.Track) -> Unit = { _, _ -> },
    val settingsExtra: @Composable () -> Unit = {},
    val downloadAll: ((List<com.yimusic.mobile.player.Track>) -> Unit)? = null,
)

private val ICONS = mapOf(
    Tab.HOME to YiIcons.Home,
    Tab.SEARCH to YiIcons.Search,
    Tab.LIBRARY to YiIcons.Library,
    Tab.DOWNLOADS to YiIcons.Download,
)

/** Quanto a barra flutuante cobre do fim das telas. */
val LocalBottomSpace = compositionLocalOf { 0.dp }

private val TABS_HEIGHT = 52.dp
private val DOCK_GAP = 8.dp

/** Quanto o player desce enquanto o gesto de voltar ainda não foi solto. */
private const val BACK_PEEK = 0.15f

@Composable
fun App(model: AppModel, slots: AppSlots = AppSlots()) {
    YiTheme(model.theme, model.playerUi.track?.artworkUrl) {
        val snackbar = remember { SnackbarHostState() }
        LaunchedEffect(model.message) {
            model.message?.let {
                snackbar.showSnackbar(it)
                model.message = null
            }
        }
        val somethingToClose = model.menuTrack != null || model.lyricsOpen || model.queueOpen ||
            model.nowPlayingOpen || model.stack.isNotEmpty() || model.tab != Tab.HOME
        BackHandler(enabled = somethingToClose) { model.back() }

        // Cada aviso sai em quem está por cima; a fila, que é outra janela, tem o seu.
        val covered = model.nowPlayingOpen || model.lyricsOpen

        val motion = remember { PlayerMotion(model.nowPlayingOpen) }
        LaunchedEffect(model.nowPlayingOpen, motion.releases) {
            val open = model.nowPlayingOpen
            val thrown = motion.takeVelocity()
            motion.progress.animateTo(if (open) 1f else 0f, Motion.player(open, thrown != 0f), if (thrown != 0f) thrown else motion.progress.velocity)
        }
        val scope = rememberCoroutineScope()
        val tabs = remember { TabMotion(model.tab.ordinal, Tab.entries.lastIndex, scope) }
        LaunchedEffect(model.tab, tabs.releases) { tabs.settle(model.tab.ordinal) }
        LaunchedEffect(tabs) { tabs.trail() }
        // O gesto de voltar já mostra o player descendo; desistir o devolve.
        PredictiveBackHandler(model.nowPlayingOpen && !model.lyricsOpen && !model.queueOpen && model.menuTrack == null) { gesture ->
            try {
                gesture.collect { motion.progress.snapTo(1 - it.progress * BACK_PEEK) }
                model.back()
            } catch (e: CancellationException) {
                motion.release(0f)
                throw e
            }
        }
        val playerVisible by remember { derivedStateOf { model.nowPlayingOpen || motion.progress.value != 0f } }

        val system = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val dock = TABS_HEIGHT + (if (model.playerUi.track != null) MINI_HEIGHT + DOCK_GAP else 0.dp) + DOCK_GAP + system

        CompositionLocalProvider(LocalContentColor provides Yi.colors.ink, LocalBottomSpace provides dock + 24.dp) {
            val ground = Yi.colors.ground
            Box(Modifier.fillMaxSize().drawBehind { drawRect(lerp(ground, Color.Black, (motion.shown * 4).coerceAtMost(1f))) }) {
                Places(model, slots, tabs, Modifier.fillMaxSize().graphicsLayer { recede(motion.shown) })
                Dock(model, motion, tabs, Modifier.align(Alignment.BottomCenter))
                if (!covered && !model.queueOpen) {
                    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = dock))
                }
                if (playerVisible) NowPlaying(model, motion)
                AnimatedVisibility(
                    model.lyricsOpen,
                    enter = slideInVertically(tween(Motion.ENTER)) { it / 5 } + fadeIn(tween(Motion.ENTER)),
                    exit = slideOutVertically(tween(Motion.EXIT)) { it / 5 } + fadeOut(tween(Motion.EXIT)),
                ) { LyricsScreen(model) }
                if (covered && !model.queueOpen) {
                    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
                }
                if (model.queueOpen) QueueSheet(model, snackbar)
                model.menuTrack?.let { track -> TrackMenu(model, track) { close -> slots.trackActions(close, track) } }
            }
        }
    }
}

private const val RECEDE = 0.08f
private val RECEDE_CORNER = 30.dp
private val TABS_DROP = 100.dp

private fun GraphicsLayerScope.recede(p: Float) {
    if (p == 0f) return
    scaleX = 1 - RECEDE * p
    scaleY = scaleX
    clip = true
    shape = RoundedCornerShape(RECEDE_CORNER * (p * 4).coerceAtMost(1f))
}

/** Mini player e abas, soltos sobre a tela. */
@Composable
private fun Dock(model: AppModel, motion: PlayerMotion, tabs: TabMotion, modifier: Modifier) {
    val ground = Yi.colors.ground
    val fade = remember(ground) { Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.46f to ground) }
    Column(
        modifier
            .fillMaxWidth()
            // As listas somem atrás dos botões em vez de serem cortadas por eles.
            .drawBehind { drawRect(fade, alpha = 1 - motion.shown) }
            .padding(top = 56.dp)
            .navigationBarsPadding()
            .padding(start = DOCK_SIDE, end = DOCK_SIDE, bottom = DOCK_GAP),
        verticalArrangement = Arrangement.spacedBy(DOCK_GAP),
    ) {
        AnimatedVisibility(
            model.playerUi.track != null,
            enter = slideInVertically(Motion.settle()) { it / 2 } + fadeIn(tween(Motion.ENTER)),
            exit = ExitTransition.None,
        ) { MiniPlayer(model, motion) }
        Tabs(
            model,
            tabs,
            Modifier.graphicsLayer {
                translationY = motion.shown * TABS_DROP.toPx()
                alpha = 1 - ramp(motion.shown, 0.1f, 0.5f)
            },
        )
    }
}

/** A cápsula segue o dedo ou desliza até a aba aberta. */
@Composable
private fun Tabs(model: AppModel, tabs: TabMotion, modifier: Modifier) {
    val capsule = Yi.colors.lift
    val haptic = LocalHapticFeedback.current
    val grab = animateFloatAsState(if (tabs.held) 1f else 0f, Motion.settle(), label = "pega")
    Row(
        modifier
            .fillMaxWidth()
            .height(TABS_HEIGHT)
            .testTag("tabs")
            .systemGestureExclusion()
            .dragTabs(
                tabs,
                Tab.entries.size,
                onSeen = { model.prepare(Tab.entries[it]) },
                onCross = { haptic.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick) },
                onDrop = { if (it != model.tab.ordinal) model.select(Tab.entries[it]) },
            )
            .drawBehind {
                val slot = size.width / Tab.entries.size
                val gap = 3.dp.toPx() - 2.dp.toPx() * grab.value
                val tail = tabs.stretch
                val tall = size.height * (1 + 0.06f * grab.value - 0.35f * abs(tail))
                drawRoundRect(
                    capsule,
                    Offset((tabs.shown + minOf(tail, 0f)) * slot + gap, (size.height - tall) / 2),
                    Size(slot * (1 + abs(tail)) - 2 * gap, tall),
                    CornerRadius(tall / 2),
                )
            }
            .selectableGroup(),
    ) {
        Tab.entries.forEach { tab ->
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .testTag("tab-${tab.name}")
                    .clip(CircleShape)
                    .selectable(tab == model.tab, interactionSource = null, indication = null, role = Role.Tab) { model.select(tab) },
                contentAlignment = Alignment.Center,
            ) {
                val lifted = Modifier.graphicsLayer {
                    val lift = tabs.near(tab.ordinal) * grab.value
                    translationY = -8.dp.toPx() * lift
                    scaleX = 1 + 0.06f * lift
                    scaleY = scaleX
                }
                Icon(ICONS.getValue(tab), tab.label, lifted.size(26.dp), tint = Yi.colors.dim)
                Icon(ICONS.getValue(tab), null, lifted.graphicsLayer { alpha = tabs.near(tab.ordinal) }.size(26.dp), tint = Yi.colors.ink)
                Text(
                    tab.label,
                    Modifier
                        .graphicsLayer {
                            val lift = tabs.near(tab.ordinal) * grab.value
                            translationY = lerp(20.dp.toPx(), 13.dp.toPx(), lift)
                            alpha = ramp(lift, 0.35f, 1f)
                        }
                        .clearAndSetSemantics {},
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 1,
                )
            }
        }
    }
}

/** Onde a pessoa está. A profundidade distingue a mesma tela aberta duas vezes. */
private data class Place(val tab: Tab, val screen: Screen?, val depth: Int)

/** As abas lado a lado, presas à cápsula. */
@Composable
private fun Places(model: AppModel, slots: AppSlots, tabs: TabMotion, modifier: Modifier) {
    // Rolagem e o que mais a tela lembrava, enquanto ela estiver na pilha.
    val memory = rememberSaveableStateHolder()
    Box(modifier.clipToBounds()) {
        Tab.entries.forEach { tab ->
            key(tab) {
                val slot = tab.ordinal
                val shown by remember { derivedStateOf { tabs.shows(slot) || (tabs.touched && abs(slot - model.tab.ordinal) <= 1) } }
                if (shown) {
                    val shift = remember(tabs) { { slot - tabs.page } }
                    CompositionLocalProvider(LocalPageShift provides shift) {
                        TabPlaces(model, slots, tab, memory, Modifier.fillMaxSize().graphicsLayer { translationX = shift() * size.width })
                    }
                }
            }
        }
    }
}

/** Avançar entra pela direita, voltar sai por ela. */
@Composable
private fun TabPlaces(model: AppModel, slots: AppSlots, tab: Tab, memory: SaveableStateHolder, modifier: Modifier) {
    val last = remember { arrayOf(Place(tab, null, 0)) }
    val current = model.tab == tab
    if (current) last[0] = Place(tab, model.stack.lastOrNull(), model.stack.size)
    AnimatedContent(
        last[0],
        modifier,
        transitionSpec = {
            val deeper = targetState.depth > initialState.depth
            val change = when {
                // A de baixo fica inteira até o fim: com as duas meio transparentes, a tela escurecia no meio.
                targetState.depth == initialState.depth -> fadeIn(tween(Motion.EXIT)) togetherWith fadeOut(snap(Motion.EXIT))
                deeper ->
                    slideInHorizontally(Motion.slide(Motion.ENTER)) { it } togetherWith
                        slideOutHorizontally(Motion.slide(Motion.ENTER)) { -it / 4 }
                else ->
                    slideInHorizontally(Motion.slide(Motion.BACK)) { -it / 4 } togetherWith
                        slideOutHorizontally(Motion.slide(Motion.BACK)) { it }
            }
            change.targetContentZIndex = targetState.depth.toFloat()
            change using null
        },
        label = "telas",
    ) { place ->
        val leaving = !current || transition.targetState == EnterExitState.PostExit
        val key = place.toString()
        memory.SaveableStateProvider(key) {
            DisposableEffect(key) {
                // Saiu da pilha: abrir de novo começa do topo.
                onDispose { if (!model.keeps(place)) memory.removeState(key) }
            }
            // Fundo próprio: durante a passagem uma tela cobre a outra.
            Box(Modifier.fillMaxSize().background(Yi.colors.ground)) {
                when (val screen = place.screen) {
                    null -> when (place.tab) {
                        Tab.HOME -> HomeScreen(model)
                        Tab.SEARCH -> SearchScreen(model)
                        Tab.LIBRARY -> LibraryScreen(model, slots.onSignIn)
                        Tab.DOWNLOADS -> slots.downloads()
                    }
                    is Screen.Collection -> CollectionScreen(model, screen, held(model.collection, leaving), slots.downloadAll)
                    is Screen.Artist -> ArtistScreen(model, screen, held(model.artist, leaving))
                    Screen.Settings -> SettingsScreen(model, slots.onSignIn, slots.version, slots.settingsExtra)
                    Screen.History -> HistoryScreen(model)
                }
            }
        }
    }
}

/** A tela ainda pode voltar a aparecer: é a raiz de uma aba ou está na pilha. */
private fun AppModel.keeps(place: Place) =
    place.screen == null || (place.tab == tab && stack.getOrNull(place.depth - 1) == place.screen)

/** Playlist e artista têm um estado só no modelo: a tela que sai guarda o último que mostrou. */
@Composable
private fun <T> held(value: T, leaving: Boolean): T {
    val last = remember { arrayOf<Any?>(value) }
    if (!leaving) last[0] = value
    @Suppress("UNCHECKED_CAST")
    return last[0] as T
}
