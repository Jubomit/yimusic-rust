package com.yimusic.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.player.Track

private val END_SPACE = PaddingValues(bottom = 24.dp)

@Composable
fun Header(title: String, onBack: (() -> Unit)? = null, actions: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(start = if (onBack == null) 16.dp else 4.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Voltar") }
        Text(
            title,
            Modifier.weight(1f).padding(vertical = 8.dp),
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        actions()
    }
}

@Composable
private fun Cards(model: AppModel, cards: List<Card>) {
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        items(cards) { card -> CardTile(card) { model.openCard(card) } }
    }
}

private fun androidx.compose.foundation.lazy.LazyListScope.tracks(model: AppModel, list: List<Track>) {
    itemsIndexed(list) { index, track ->
        TrackRow(
            track,
            onClick = { model.player.play(list, index) },
            onMenu = { model.menuTrack = track },
            active = model.playerUi.track?.id == track.id,
        )
    }
}

private fun androidx.compose.foundation.lazy.LazyListScope.sections(model: AppModel, sections: List<Section>) {
    sections.forEach { section ->
        item { SectionTitle(section.title) }
        if (section.playlists.isNotEmpty()) item { Cards(model, section.playlists) }
        tracks(model, section.tracks)
    }
}

@Composable
fun HomeScreen(model: AppModel) {
    Column(Modifier.fillMaxSize()) {
        Header("YiMusic") {
            IconButton(onClick = { model.open(Screen.History) }) { Icon(Icons.Filled.History, "Histórico") }
            IconButton(onClick = { model.open(Screen.Settings) }) { Icon(Icons.Filled.Settings, "Configurações") }
        }
        Loaded(model.home, model::loadHome) { sections ->
            if (sections.isEmpty()) {
                Centered("Nada por aqui ainda. Use a busca.", "Recarregar", model::loadHome)
            } else {
                LazyColumn(Modifier.testTag("home"), contentPadding = END_SPACE) { sections(model, sections) }
            }
        }
    }
}

@Composable
fun SearchScreen(model: AppModel) {
    val focus = LocalFocusManager.current
    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            value = model.query,
            onValueChange = { model.query = it.take(200) },
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("search"),
            placeholder = { Text("Músicas, artistas, playlists ou link") },
            leadingIcon = { Icon(Icons.Filled.Search, null) },
            trailingIcon = {
                if (model.query.isNotEmpty()) {
                    IconButton(onClick = { model.query = "" }) { Icon(Icons.Filled.Close, "Limpar") }
                }
            },
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = {
                focus.clearFocus()
                model.search()
            }),
        )
        if (model.results == Load.Idle || model.query.isEmpty()) {
            LazyColumn {
                items(model.searches) { q ->
                    ListItem(
                        headlineContent = { Text(q) },
                        leadingContent = { Icon(Icons.Filled.History, null) },
                        modifier = Modifier.clickable {
                            focus.clearFocus()
                            model.search(q)
                        },
                    )
                }
            }
        } else {
            Loaded(model.results, { model.search() }) { result ->
                if (result.tracks.isEmpty() && result.videos.isEmpty() && result.playlists.isEmpty() && result.artists.isEmpty()) {
                    Centered("Nenhum resultado para \"${model.query}\".")
                } else {
                    LazyColumn(Modifier.testTag("results"), contentPadding = END_SPACE) {
                        if (result.artists.isNotEmpty()) {
                            item { SectionTitle("Artistas") }
                            item { Cards(model, result.artists) }
                        }
                        if (result.tracks.isNotEmpty()) item { SectionTitle("Músicas") }
                        tracks(model, result.tracks)
                        if (result.playlists.isNotEmpty()) {
                            item { SectionTitle("Playlists e álbuns") }
                            item { Cards(model, result.playlists) }
                        }
                        if (result.videos.isNotEmpty()) item { SectionTitle("Vídeos") }
                        tracks(model, result.videos)
                    }
                }
            }
        }
    }
}

@Composable
fun LibraryScreen(model: AppModel, onSignIn: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        Header("Biblioteca") {
            IconButton(onClick = { model.open(Screen.History) }) { Icon(Icons.Filled.History, "Histórico") }
        }
        if (!model.signedIn) {
            Centered("Entre com sua conta do YouTube Music para ver curtidas e playlists.", "Entrar", onSignIn)
            return@Column
        }
        Loaded(model.library, model::loadLibrary) { all ->
            val playlists = all.filterNot { it.id == "LM" || it.id == "VLLM" }
            LazyColumn(Modifier.testTag("library"), contentPadding = END_SPACE) {
                item {
                    ListItem(
                        headlineContent = { Text("Músicas curtidas") },
                        leadingContent = { Icon(Icons.Filled.Favorite, null, tint = MaterialTheme.colorScheme.primary) },
                        modifier = Modifier.clickable {
                            model.open(Screen.Collection(Screen.Kind.LIKED, "LM", "Músicas curtidas"))
                        },
                    )
                }
                items(playlists) { card ->
                    ListItem(
                        headlineContent = { Text(card.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        supportingContent = { Text(card.subtitle, maxLines = 1) },
                        leadingContent = { Cover(card.cover, 52.dp) },
                        modifier = Modifier.clickable { model.openCard(card) },
                    )
                }
                if (playlists.isEmpty()) item { Text("Nenhuma playlist.", Modifier.padding(16.dp)) }
            }
        }
    }
}

@Composable
fun CollectionScreen(model: AppModel, screen: Screen.Collection, state: Load<Collection>, downloadAll: ((List<Track>) -> Unit)? = null) {
    Column(Modifier.fillMaxSize()) {
        Header(screen.title, onBack = { model.back() }) {
            val tracks = (state as? Load.Ready)?.value?.tracks.orEmpty()
            if (downloadAll != null && tracks.isNotEmpty()) {
                IconButton(onClick = {
                    downloadAll(tracks)
                    model.message = "Baixando ${tracks.size.coerceAtMost(200)} músicas"
                }) { Icon(Icons.Filled.Download, "Baixar tudo") }
            }
        }
        Loaded(state, model::retryDetail, { DetailSkeleton() }) { collection ->
            LazyColumn(Modifier.testTag("collection"), contentPadding = END_SPACE) {
                item {
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                        Cover(collection.cover, 180.dp)
                        Text(
                            "${collection.tracks.size} músicas",
                            Modifier.padding(8.dp),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Button(onClick = { model.player.play(collection.tracks) }, enabled = collection.tracks.isNotEmpty()) {
                                Icon(Icons.Filled.PlayArrow, null)
                                Text("Tocar")
                            }
                            OutlinedButton(
                                onClick = { model.player.play(collection.tracks, shuffle = true) },
                                enabled = collection.tracks.isNotEmpty(),
                            ) {
                                Icon(Icons.Filled.Shuffle, null)
                                Text("Aleatório")
                            }
                        }
                    }
                }
                tracks(model, collection.tracks)
            }
        }
    }
}

@Composable
fun ArtistScreen(model: AppModel, screen: Screen.Artist, state: Load<Artist>) {
    Column(Modifier.fillMaxSize()) {
        Header(screen.name, onBack = { model.back() })
        Loaded(state, model::retryDetail, { DetailSkeleton(round = true) }) { artist ->
            LazyColumn(Modifier.testTag("artist"), contentPadding = END_SPACE) {
                item {
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                        Cover(artist.cover, 180.dp, round = true)
                    }
                }
                if (artist.tracks.isNotEmpty()) item { SectionTitle("Músicas") }
                tracks(model, artist.tracks)
                sections(model, artist.sections)
            }
        }
    }
}

@Composable
fun HistoryScreen(model: AppModel) {
    Column(Modifier.fillMaxSize()) {
        Header("Histórico", onBack = { model.back() }) {
            if (model.history.isNotEmpty()) {
                IconButton(onClick = model::clearHistory) { Icon(Icons.Filled.Close, "Limpar histórico") }
            }
        }
        if (model.history.isEmpty()) {
            Centered("O que você ouvir aparece aqui.")
        } else {
            LazyColumn(contentPadding = END_SPACE) { tracks(model, model.history.map { it.track }) }
        }
    }
}
