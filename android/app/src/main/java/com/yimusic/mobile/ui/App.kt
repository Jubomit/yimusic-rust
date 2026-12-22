package com.yimusic.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.testTag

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
    Tab.HOME to Icons.Filled.Home,
    Tab.SEARCH to Icons.Filled.Search,
    Tab.LIBRARY to Icons.Filled.LibraryMusic,
    Tab.DOWNLOADS to Icons.Filled.Download,
)

@Composable
fun App(model: AppModel, slots: AppSlots = AppSlots()) {
    YiTheme(model.theme) {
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

        val motion = remember { PlayerMotion(model.nowPlayingOpen) }
        LaunchedEffect(model.nowPlayingOpen, motion.releases) {
            val open = model.nowPlayingOpen
            motion.progress.animateTo(if (open) 1f else 0f, if (open) Motion.settle() else Motion.leave(), motion.takeVelocity())
        }
        val playerVisible by remember { derivedStateOf { model.nowPlayingOpen || motion.progress.value > 0f } }

        Box(Modifier.fillMaxSize()) {
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                bottomBar = {
                    Column {
                        MiniPlayer(model, motion)
                        NavigationBar {
                            Tab.entries.forEach { tab ->
                                NavigationBarItem(
                                    selected = model.tab == tab,
                                    onClick = { model.select(tab) },
                                    icon = { Icon(ICONS.getValue(tab), null) },
                                    label = { Text(tab.label, maxLines = 1) },
                                    modifier = Modifier.testTag("tab-${tab.name}"),
                                )
                            }
                        }
                    }
                },
            ) { padding ->
                Places(model, slots, Modifier.fillMaxSize().padding(padding))
            }
            if (playerVisible) NowPlaying(model, motion)
            AnimatedVisibility(
                model.lyricsOpen,
                enter = slideInVertically(tween(Motion.ENTER)) { it / 5 } + fadeIn(tween(Motion.ENTER)),
                exit = slideOutVertically(tween(Motion.EXIT)) { it / 5 } + fadeOut(tween(Motion.EXIT)),
            ) { LyricsScreen(model) }
            if (model.queueOpen) QueueSheet(model)
            model.menuTrack?.let { track -> TrackMenu(model, track) { close -> slots.trackActions(close, track) } }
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
        Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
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
