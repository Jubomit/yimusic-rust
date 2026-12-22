package com.yimusic.mobile.ui

import androidx.activity.compose.BackHandler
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
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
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

        Box(Modifier.fillMaxSize()) {
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                bottomBar = {
                    Column {
                        MiniPlayer(model)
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
                Box(Modifier.fillMaxSize().padding(padding)) {
                    when (val screen = model.stack.lastOrNull()) {
                        null -> when (model.tab) {
                            Tab.HOME -> HomeScreen(model)
                            Tab.SEARCH -> SearchScreen(model)
                            Tab.LIBRARY -> LibraryScreen(model, slots.onSignIn)
                            Tab.DOWNLOADS -> slots.downloads()
                        }
                        is Screen.Collection -> CollectionScreen(model, screen, slots.downloadAll)
                        is Screen.Artist -> ArtistScreen(model, screen)
                        Screen.Settings -> SettingsScreen(model, slots.onSignIn, slots.version, slots.settingsExtra)
                        Screen.History -> HistoryScreen(model)
                        Screen.Equalizer -> EqualizerScreen(model)
                    }
                }
            }
            if (model.nowPlayingOpen) NowPlaying(model)
            if (model.lyricsOpen) LyricsScreen(model)
            if (model.queueOpen) QueueSheet(model)
            model.menuTrack?.let { track -> TrackMenu(model, track) { close -> slots.trackActions(close, track) } }
        }
    }
}
