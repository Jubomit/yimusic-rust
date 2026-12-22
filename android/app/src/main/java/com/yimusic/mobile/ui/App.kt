package com.yimusic.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.animateColorAsState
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
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.player.Track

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

private val DOCK_SHAPE = RoundedCornerShape(30.dp)
private val TABS_HEIGHT = 66.dp
private val DOCK_GAP = 8.dp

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
            motion.progress.animateTo(if (open) 1f else 0f, if (open) Motion.settle() else Motion.leave(), motion.takeVelocity())
        }
        val playerVisible by remember { derivedStateOf { model.nowPlayingOpen || motion.progress.value > 0f } }

        val system = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val dock = TABS_HEIGHT + (if (model.playerUi.track != null) MINI_HEIGHT else 0.dp) + DOCK_GAP + system

        CompositionLocalProvider(LocalContentColor provides Yi.colors.ink, LocalBottomSpace provides dock + 24.dp) {
            Box(Modifier.fillMaxSize().background(Yi.colors.ground)) {
                Places(model, slots, Modifier.fillMaxSize())
                Dock(model, motion, Modifier.align(Alignment.BottomCenter))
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

/** Mini player e abas numa peça só, solta sobre a tela. */
@Composable
private fun Dock(model: AppModel, motion: PlayerMotion, modifier: Modifier) {
    val ground = Yi.colors.ground
    Box(
        modifier
            .fillMaxWidth()
            // As listas somem atrás da barra em vez de serem cortadas por ela.
            .background(Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.75f to ground))
            .padding(top = 40.dp)
            .navigationBarsPadding()
            .padding(start = 10.dp, end = 10.dp, bottom = DOCK_GAP),
    ) {
        Column(Modifier.fillMaxWidth().clip(DOCK_SHAPE).background(Yi.colors.slab)) {
            MiniPlayer(model, motion)
            Row(Modifier.fillMaxWidth().height(TABS_HEIGHT).selectableGroup()) {
                Tab.entries.forEach { tab ->
                    val selected = model.tab == tab
                    val color by animateColorAsState(if (selected) Yi.colors.pop else Yi.colors.dim, tween(Motion.FADE), label = "aba")
                    Column(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .testTag("tab-${tab.name}")
                            .selectable(selected, role = Role.Tab) { model.select(tab) },
                        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Icon(ICONS.getValue(tab), null, tint = color)
                        Text(tab.label, maxLines = 1, style = MaterialTheme.typography.labelMedium, color = color)
                    }
                }
            }
        }
    }
}

/** Onde a pessoa está. A profundidade distingue a mesma tela aberta duas vezes. */
private data class Place(val tab: Tab, val screen: Screen?, val depth: Int)

/** Avançar entra pela direita, voltar sai por ela; trocar de aba só dissolve. */
@Composable
private fun Places(model: AppModel, slots: AppSlots, modifier: Modifier) {
    AnimatedContent(
        Place(model.tab, model.stack.lastOrNull(), model.stack.size),
        modifier.clipToBounds(),
        transitionSpec = {
            val deeper = targetState.depth > initialState.depth
            val change = when {
                targetState.tab != initialState.tab || targetState.depth == initialState.depth ->
                    fadeIn(tween(Motion.EXIT)) togetherWith fadeOut(tween(Motion.EXIT))
                deeper ->
                    slideInHorizontally(tween(Motion.ENTER)) { it } togetherWith
                        slideOutHorizontally(tween(Motion.ENTER)) { -it / 4 }
                else ->
                    slideInHorizontally(tween(Motion.EXIT)) { -it / 4 } togetherWith
                        slideOutHorizontally(tween(Motion.EXIT)) { it }
            }
            change.targetContentZIndex = targetState.depth.toFloat()
            change using null
        },
        label = "telas",
    ) { place ->
        val leaving = transition.targetState == EnterExitState.PostExit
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
                Screen.Equalizer -> EqualizerScreen(model)
            }
        }
    }
}

/** Playlist e artista têm um estado só no modelo: a tela que sai guarda o último que mostrou. */
@Composable
private fun <T> held(value: T, leaving: Boolean): T {
    val last = remember { arrayOf<Any?>(value) }
    if (!leaving) last[0] = value
    @Suppress("UNCHECKED_CAST")
    return last[0] as T
}
