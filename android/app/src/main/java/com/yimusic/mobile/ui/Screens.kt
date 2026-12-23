package com.yimusic.mobile.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.player.Track

/** Fim das listas: sobra espaço para a barra flutuante. */
@Composable
fun endSpace() = PaddingValues(bottom = LocalBottomSpace.current)

val LocalPageShift = compositionLocalOf { { 0f } }

private val TITLE_LAG = 54.dp

/** Título grande da tela; com `onBack`, a seta fica numa linha própria, junto das ações. */
@Composable
fun Header(title: String, onBack: (() -> Unit)? = null, actions: @Composable () -> Unit = {}) {
    val shift = LocalPageShift.current
    Column(Modifier.fillMaxWidth().statusBarsPadding().padding(top = 8.dp, bottom = 12.dp)) {
        if (onBack != null) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) { Icon(YiIcons.Back, "Voltar") }
                Spacer(Modifier.weight(1f))
                actions()
            }
        }
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                title,
                Modifier.weight(1f).graphicsLayer { translationX = shift() * TITLE_LAG.toPx() }.padding(vertical = 4.dp),
                style = MaterialTheme.typography.displaySmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (onBack == null) actions()
        }
    }
}

/** Rolagem da lista principal de uma aba; tocar na aba já aberta volta ao topo. */
@Composable
fun rememberTabList(model: AppModel, tab: Tab): LazyListState {
    val list = rememberLazyListState()
    val first = remember { model.topRequests }
    LaunchedEffect(model.topRequests) {
        if (model.topRequests != first && model.tab == tab) list.animateScrollToItem(0)
    }
    return list
}

@Composable
private fun Cards(model: AppModel, cards: List<Card>, posters: Boolean = false) {
    LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        items(cards) { card ->
            if (posters && card.kind != "artist") Poster(card) { model.openCard(card) } else CardTile(card) { model.openCard(card) }
        }
    }
}

/** `appear`: as linhas entram aos poucos quando a lista chega depois da tela. */
private fun androidx.compose.foundation.lazy.LazyListScope.tracks(model: AppModel, list: List<Track>, appear: Boolean = false) {
    itemsIndexed(list, key = if (appear) { i, _ -> "faixa-$i" } else null) { index, track ->
        TrackRow(
            track,
            onClick = { model.player.play(list, index) },
            onMenu = { model.menuTrack = track },
            modifier = if (appear) Modifier.animateItem(fadeInSpec = tween(Motion.ENTER), placementSpec = null, fadeOutSpec = null) else Modifier,
            active = model.playerUi.track?.id == track.id,
        )
    }
}

/** `posters`: a primeira prateleira de playlists sai em destaque. */
private fun androidx.compose.foundation.lazy.LazyListScope.sections(model: AppModel, sections: List<Section>, posters: Boolean = false) {
    val first = if (posters) sections.indexOfFirst { it.playlists.isNotEmpty() } else -1
    sections.forEachIndexed { i, section ->
        item { SectionTitle(section.title) }
        if (section.playlists.isNotEmpty()) item {
            Cards(model, section.playlists, posters = i == first)
            if (section.tracks.isNotEmpty()) Spacer(Modifier.height(12.dp))
        }
        tracks(model, section.tracks)
    }
}

@Composable
private fun HomeActions(model: AppModel) {
    RoundButton(YiIcons.History, "Histórico") { model.open(Screen.History) }
    Spacer(Modifier.width(8.dp))
    RoundButton(YiIcons.Settings, "Configurações") { model.open(Screen.Settings) }
}

/** A música da vez abre o início, em capa cheia. */
@Composable
private fun Hero(model: AppModel, track: Track) {
    val state = model.playerUi
    Box(Modifier.fillMaxWidth()) {
        SwapArt(track.artworkUrl, Modifier.fillMaxWidth().height(430.dp).dissolveBottom(0.34f to 1f, 0.68f to 0.2f, 0.92f to 0f))
        Row(Modifier.statusBarsPadding().padding(start = 20.dp, end = 16.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Logo(40.dp)
            Spacer(Modifier.weight(1f))
            HomeActions(model)
        }
        // O lugar do título é fixo: a lista embaixo não pula quando a faixa muda.
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 296.dp)) {
            AnimatedContent(track, transitionSpec = { replaceText() }, contentAlignment = Alignment.BottomStart, contentKey = { it.id }, label = "destaque") { shown ->
                Column(Modifier.fillMaxWidth()) {
                    SongTitle(shown.title)
                    val left = state.durationMs - state.positionMs
                    Text(
                        when {
                            // A que está saindo não mostra o tempo da que entra.
                            shown.id != track.id -> shown.artist
                            state.ad -> "Anúncio do YouTube"
                            state.durationMs > 0 && left > 0 -> "${shown.artist}, faltam ${formatTime(left)}"
                            else -> shown.artist
                        },
                        Modifier.padding(top = 4.dp, bottom = 16.dp),
                        style = MaterialTheme.typography.bodyLarge.steady,
                        color = Yi.colors.dim,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    Modifier
                        .height(56.dp)
                        .clip(CircleShape)
                        .background(Yi.colors.pop)
                        .clickable(role = Role.Button, onClick = model.player::toggle)
                        .animateContentSize(Motion.settle())
                        .padding(start = 18.dp, end = 26.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.clearAndSetSemantics {}) { PlayPauseIcon(state, 28.dp) }
                    Text(if (state.active) "Pausar" else "Continuar", style = MaterialTheme.typography.labelLarge, color = Yi.colors.onPop)
                }
                key(track.id) {
                    LikeButton(track.id in model.liked, Modifier.size(56.dp).background(Yi.colors.slab, CircleShape)) { model.toggleLike(track) }
                }
            }
        }
    }
}

@Composable
fun HomeScreen(model: AppModel) {
    val track = model.playerUi.track
    val ready = (model.home as? Load.Ready)?.value?.isNotEmpty() == true
    Box(Modifier.fillMaxSize()) {
        HomeContent(model, track, ready)
        StatusScrim()
    }
}

@Composable
private fun HomeContent(model: AppModel, track: Track?, ready: Boolean) {
    Column(Modifier.fillMaxSize()) {
        if (track == null || !ready) Header("Início") { HomeActions(model) }
        Loaded(model.home, model::loadHome) { sections ->
            if (sections.isEmpty()) {
                Centered("Nada por aqui ainda. Use a busca.", "Recarregar", model::loadHome)
            } else {
                LazyColumn(Modifier.testTag("home"), rememberTabList(model, Tab.HOME), contentPadding = endSpace()) {
                    if (track != null) item(key = "hero") { Hero(model, track) }
                    sections(model, sections, posters = true)
                }
            }
        }
    }
}

@Composable
fun SearchScreen(model: AppModel) {
    val focus = LocalFocusManager.current
    Column(Modifier.fillMaxSize()) {
        Header("Buscar")
        TextField(
            value = model.query,
            onValueChange = { model.query = it.take(200) },
            modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, bottom = 8.dp).testTag("search"),
            placeholder = { Text("Música, artista ou link", color = Yi.colors.dim) },
            leadingIcon = { Icon(YiIcons.Search, null) },
            trailingIcon = {
                if (model.query.isNotEmpty()) {
                    IconButton(onClick = { model.query = "" }) { Icon(YiIcons.Close, "Limpar") }
                }
            },
            singleLine = true,
            shape = RoundedCornerShape(20.dp),
            colors = TextFieldDefaults.colors(
                focusedContainerColor = Yi.colors.lift,
                unfocusedContainerColor = Yi.colors.slab,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                focusedLeadingIconColor = Yi.colors.ink,
                unfocusedLeadingIconColor = Yi.colors.dim,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = {
                focus.clearFocus()
                model.search()
            }),
        )
        if (model.results == Load.Idle || model.query.isEmpty()) {
            LazyColumn(contentPadding = endSpace()) {
                if (model.searches.isNotEmpty()) item { SectionTitle("Buscas recentes") }
                items(model.searches) { q ->
                    LineItem(q, YiIcons.History) {
                        focus.clearFocus()
                        model.search(q)
                    }
                }
                val heard = model.history.map { it.track }.distinctBy { it.id }.take(10)
                if (heard.isNotEmpty()) item { SectionTitle("Ouvidas há pouco") }
                tracks(model, heard)
            }
        } else {
            Loaded(model.results, { model.search() }) { result ->
                if (result.tracks.isEmpty() && result.videos.isEmpty() && result.playlists.isEmpty() && result.artists.isEmpty()) {
                    Centered("Nada encontrado para \"${model.query}\". Confira a grafia ou busque só pelo artista.")
                } else {
                    LazyColumn(Modifier.testTag("results"), contentPadding = endSpace()) {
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
            IconButton(onClick = { model.open(Screen.History) }) { Icon(YiIcons.History, "Histórico") }
        }
        if (!model.signedIn) {
            Centered("Entre com sua conta do YouTube Music para ver curtidas e playlists.", "Entrar", onSignIn)
            return@Column
        }
        Loaded(model.library, model::loadLibrary) { all ->
            val playlists = all.filterNot { it.id == "LM" || it.id == "VLLM" }
            LazyColumn(Modifier.testTag("library"), rememberTabList(model, Tab.LIBRARY), contentPadding = endSpace()) {
                item {
                    LikedTile(all.firstOrNull { it.id == "LM" || it.id == "VLLM" }?.cover) {
                        model.open(Screen.Collection(Screen.Kind.LIKED, "LM", "Músicas curtidas", all.firstOrNull { it.id == "LM" || it.id == "VLLM" }?.cover.orEmpty()))
                    }
                }
                item { SectionTitle("Playlists") }
                items(playlists) { card ->
                    Row(
                        Modifier.fillMaxWidth().clickable { model.openCard(card) }.padding(horizontal = 20.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Cover(card.cover, 76.dp, corner = 16.dp)
                        Column(Modifier.weight(1f)) {
                            Text(card.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleLarge)
                            if (card.subtitle.isNotEmpty()) {
                                Text(card.subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Yi.colors.dim)
                            }
                        }
                    }
                }
                if (playlists.isEmpty()) item { Text("Nenhuma playlist.", Modifier.padding(horizontal = 20.dp), color = Yi.colors.dim) }
            }
        }
    }
}

@Composable
private fun LikedTile(cover: String?, onClick: () -> Unit) {
    Row(
        Modifier
            .padding(horizontal = 20.dp)
            .fillMaxWidth()
            .height(96.dp)
            .clip(RoundedCornerShape(24.dp))
            .background(Yi.colors.slab)
            .clickable(onClick = onClick),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(96.dp).background(Yi.colors.lift), contentAlignment = Alignment.Center) {
            Icon(YiIcons.HeartFull, null, Modifier.size(36.dp), tint = Yi.colors.heart)
            if (!cover.isNullOrEmpty()) Art(cover, Modifier.fillMaxSize())
        }
        Text("Músicas curtidas", Modifier.weight(1f).padding(horizontal = 18.dp), style = MaterialTheme.typography.titleLarge)
    }
}

/** Capa que vai de borda a borda e se dissolve no fundo, com o nome por cima. */
@Composable
private fun CoverHeader(cover: String?, title: String, subtitle: String?, content: @Composable () -> Unit = {}) {
    Box(Modifier.fillMaxWidth()) {
        SwapArt(cover, Modifier.fillMaxWidth().height(380.dp).dissolveBottom(0.34f to 1f, 0.68f to 0.2f, 0.92f to 0f))
        Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 262.dp, bottom = 16.dp)) {
            Text(
                title,
                style = if (title.length <= 34) MaterialTheme.typography.displaySmall else MaterialTheme.typography.headlineSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) Text(subtitle, Modifier.padding(top = 4.dp), color = Yi.colors.dim)
            content()
        }
    }
}

/** Voltar e ações ficam parados sobre a capa enquanto a lista rola. */
@Composable
private fun FloatingActions(onBack: () -> Unit, actions: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 16.dp, vertical = 8.dp)) {
        RoundButton(YiIcons.Back, "Voltar", onClick = onBack)
        Spacer(Modifier.weight(1f))
        actions()
    }
}

@Composable
fun CollectionScreen(model: AppModel, screen: Screen.Collection, state: Load<Collection>, downloadAll: ((List<Track>) -> Unit)? = null) {
    Box(Modifier.fillMaxSize()) {
        if (state is Load.Error) {
            Centered(state.message, "Tentar de novo", model::retryDetail)
        } else {
            val tracks = (state as? Load.Ready)?.value?.tracks
            // Nome e capa vêm de quem abriu a tela: só a lista espera a rede.
            LazyColumn(Modifier.testTag("collection"), contentPadding = endSpace()) {
                item(key = "capa") {
                    val loaded = (state as? Load.Ready)?.value?.cover.orEmpty()
                    // Curtidas não têm capa própria: usa a da primeira música.
                    val cover = loaded.ifEmpty { screen.cover }.ifEmpty { tracks?.firstOrNull()?.artworkUrl }
                    val count = when (tracks?.size) {
                        null -> "Carregando"
                        1 -> "1 música"
                        else -> "${tracks.size} músicas"
                    }
                    CoverHeader(cover, screen.title, count) {
                        val some = !tracks.isNullOrEmpty()
                        Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = { model.player.play(tracks.orEmpty()) }, Modifier.weight(1f).height(56.dp), enabled = some) {
                                // Desligado, o botão é cinza: o recorte do Y precisa da mesma cor que está atrás.
                                PlayGlyph(28.dp, LocalContentColor.current, if (some) Yi.colors.pop else Yi.colors.ground)
                                Spacer(Modifier.width(6.dp))
                                Text("Tocar")
                            }
                            Button(
                                onClick = { model.player.play(tracks.orEmpty(), shuffle = true) },
                                Modifier.weight(1f).height(56.dp),
                                enabled = some,
                                colors = ButtonDefaults.buttonColors(containerColor = Yi.colors.slab, contentColor = Yi.colors.ink),
                            ) {
                                Icon(YiIcons.Shuffle, null)
                                Spacer(Modifier.width(10.dp))
                                Text("Aleatório", maxLines = 1)
                            }
                        }
                    }
                }
                if (tracks == null) item(key = "esqueleto") { Skeleton { ListSkeleton() } } else tracks(model, tracks, appear = true)
            }
        }
        StatusScrim()
        FloatingActions({ model.back() }) {
            val tracks = (state as? Load.Ready)?.value?.tracks.orEmpty()
            if (downloadAll != null && tracks.isNotEmpty()) {
                RoundButton(YiIcons.Download, "Baixar tudo") {
                    downloadAll(tracks)
                    model.message = "Baixando ${tracks.size.coerceAtMost(200)} músicas"
                }
            }
        }
    }
}

@Composable
fun ArtistScreen(model: AppModel, screen: Screen.Artist, state: Load<Artist>) {
    Box(Modifier.fillMaxSize()) {
        if (state is Load.Error) {
            Centered(state.message, "Tentar de novo", model::retryDetail)
        } else {
            val artist = (state as? Load.Ready)?.value
            LazyColumn(Modifier.testTag("artist"), contentPadding = endSpace()) {
                item(key = "capa") { CoverHeader(artist?.cover.orEmpty().ifEmpty { screen.cover }, screen.name, null) }
                if (artist == null) {
                    item(key = "esqueleto") { Skeleton { ListSkeleton() } }
                } else {
                    if (artist.tracks.isNotEmpty()) item { SectionTitle("Músicas") }
                    tracks(model, artist.tracks, appear = true)
                    sections(model, artist.sections)
                }
            }
        }
        StatusScrim()
        FloatingActions({ model.back() })
    }
}

@Composable
fun HistoryScreen(model: AppModel) {
    Column(Modifier.fillMaxSize()) {
        Header("Histórico", onBack = { model.back() }) {
            if (model.history.isNotEmpty()) {
                TextButton(onClick = model::clearHistory) { Text("Limpar") }
            }
        }
        if (model.history.isEmpty()) {
            Centered("O que você ouvir aparece aqui.")
        } else {
            LazyColumn(contentPadding = endSpace()) { tracks(model, model.history.map { it.track }) }
        }
    }
}
