package com.yimusic.mobile.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yimusic.mobile.core.AccountStatus
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.core.SearchResult
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.data.LocalData
import com.yimusic.mobile.data.MusicSource
import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.Track
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

sealed interface Load<out T> {
    data object Idle : Load<Nothing>
    data object Loading : Load<Nothing>
    data class Error(val message: String) : Load<Nothing>
    data class Ready<T>(val value: T) : Load<T>
}

enum class Tab(val label: String) { HOME("Início"), SEARCH("Buscar"), LIBRARY("Biblioteca"), DOWNLOADS("Downloads") }

sealed interface Screen {
    /** `cover` já é conhecida por quem abriu: aparece antes de o resto chegar. */
    data class Collection(val kind: Kind, val id: String, val title: String, val cover: String = "") : Screen
    data class Artist(val id: String, val name: String, val cover: String = "") : Screen
    data object Settings : Screen
    data object History : Screen

    enum class Kind { PLAYLIST, ALBUM, LIKED }
}

private const val MAX_SEEN = 20

/** Estado e ações da interface. Sem dependência do Android, para ser testável. */
class AppModel(
    private val source: MusicSource,
    val player: PlayerControls,
    private val local: LocalData,
    private val scope: CoroutineScope,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    var tab by mutableStateOf(Tab.HOME)
        private set
    val stack = mutableStateListOf<Screen>()
    var playerUi by mutableStateOf(PlayerUi())
        private set
    var nowPlayingOpen by mutableStateOf(false)
    var queueOpen by mutableStateOf(false)
    var lyricsOpen by mutableStateOf(false)
    var menuTrack by mutableStateOf<Track?>(null)
    var message by mutableStateOf<String?>(null)

    var home by mutableStateOf<Load<List<Section>>>(Load.Idle)
        private set
    var library by mutableStateOf<Load<List<Card>>>(Load.Idle)
        private set
    var query by mutableStateOf("")
    var results by mutableStateOf<Load<SearchResult>>(Load.Idle)
        private set
    var collection by mutableStateOf<Load<com.yimusic.mobile.core.Collection>>(Load.Idle)
        private set
    var artist by mutableStateOf<Load<com.yimusic.mobile.core.Artist>>(Load.Idle)
        private set
    var lyrics by mutableStateOf<Load<com.yimusic.mobile.core.Lyrics>>(Load.Idle)
        private set
    var account by mutableStateOf<AccountStatus?>(null)
        private set
    var signedIn by mutableStateOf(false)
        private set
    var liked by mutableStateOf(setOf<String>())
        private set
    var searches by mutableStateOf(listOf<String>())
        private set
    var history by mutableStateOf(listOf<com.yimusic.mobile.data.HistoryItem>())
        private set
    var theme by mutableStateOf("auto")
        private set
    var audio by mutableStateOf(AudioSettings())
        private set

    /** Muda quando a pessoa toca na aba em que já está: a lista volta ao topo. */
    var topRequests by mutableStateOf(0)
        private set

    /** O que as telas abertas já mostraram: voltar a uma delas não carrega de novo. */
    private val seen = object : LinkedHashMap<Screen, Any>() {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Screen, Any>) = size > MAX_SEEN
    }

    private var homeJob: Job? = null
    private var searchJob: Job? = null
    private var detailJob: Job? = null
    private var lyricsJob: Job? = null

    fun start() {
        theme = local.theme()
        audio = local.audio()
        searches = local.searches()
        history = local.history()
        signedIn = source.signedIn
        loadHome(saved = true)
        if (signedIn) {
            refreshAccount()
            loadLikes()
        }
    }

    /** Para o coração já vir marcado. Sem aviso em caso de falha: a tela de curtidas mostra o erro. */
    private fun loadLikes() {
        scope.launch {
            try {
                liked = liked + source.liked().tracks.map { it.id }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
            }
        }
    }

    private fun <T> load(set: (Load<T>) -> Unit, block: suspend () -> T) = scope.launch {
        set(Load.Loading)
        try {
            set(Load.Ready(block()))
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            set(Load.Error(e.userMessage()))
        }
    }

    /** Ação sem tela própria: o erro vira aviso. */
    private fun act(success: String? = null, block: suspend () -> Unit) {
        scope.launch {
            try {
                block()
                success?.let { message = it }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                message = e.userMessage()
            }
        }
    }

    fun select(next: Tab) {
        if (next == tab && stack.isEmpty()) topRequests++
        tab = next
        stack.clear()
        prepare(next)
    }

    fun prepare(next: Tab) {
        if (next == Tab.LIBRARY && signedIn && library !is Load.Ready && library !is Load.Loading) loadLibrary()
        if (next == Tab.HOME && home is Load.Error) loadHome()
    }

    fun open(screen: Screen) {
        nowPlayingOpen = false
        queueOpen = false
        lyricsOpen = false
        menuTrack = null
        stack.add(screen)
        loadDetail(screen)
    }

    /** Devolve false quando não há o que fechar (o Android sai do app). */
    fun back(): Boolean {
        when {
            menuTrack != null -> menuTrack = null
            lyricsOpen -> lyricsOpen = false
            queueOpen -> queueOpen = false
            nowPlayingOpen -> nowPlayingOpen = false
            stack.isNotEmpty() -> {
                stack.removeAt(stack.lastIndex)
                stack.lastOrNull()?.let { loadDetail(it, returning = true) }
            }
            tab != Tab.HOME -> tab = Tab.HOME
            else -> return false
        }
        return true
    }

    /** Ao voltar, vale o que a tela já tinha; ao abrir, sempre busca de novo. */
    private fun loadDetail(screen: Screen, returning: Boolean = false) {
        detailJob?.cancel()
        val kept = if (returning) seen[screen] else null
        when (screen) {
            is Screen.Collection -> if (kept is com.yimusic.mobile.core.Collection) {
                collection = Load.Ready(kept)
            } else {
                detailJob = load({ collection = it }) {
                    when (screen.kind) {
                        Screen.Kind.PLAYLIST -> source.playlist(screen.id)
                        Screen.Kind.ALBUM -> source.album(screen.id)
                        Screen.Kind.LIKED -> source.liked().also { c -> liked = liked + c.tracks.map { it.id } }
                    }.also { seen[screen] = it }
                }
            }
            is Screen.Artist -> if (kept is com.yimusic.mobile.core.Artist) {
                artist = Load.Ready(kept)
            } else {
                detailJob = load({ artist = it }) { source.artist(screen.id).also { seen[screen] = it } }
            }
            Screen.History -> history = local.history()
            else -> {}
        }
    }

    fun retryDetail() {
        stack.lastOrNull()?.let(::loadDetail)
    }

    fun openCard(card: Card) {
        when {
            card.kind == "artist" -> open(Screen.Artist(card.id, card.title, card.cover))
            card.id.startsWith("MPRE") || card.kind == "album" -> open(Screen.Collection(Screen.Kind.ALBUM, card.id, card.title, card.cover))
            else -> open(Screen.Collection(Screen.Kind.PLAYLIST, card.id, card.title, card.cover))
        }
    }

    fun loadHome() = loadHome(saved = false)

    /** `saved`: mostra o último Início enquanto o novo não chega (e se ele não chegar). */
    private fun loadHome(saved: Boolean) {
        homeJob?.cancel()
        homeJob = scope.launch {
            home = Load.Loading
            val old = if (saved) source.savedHome() else emptyList()
            if (old.isNotEmpty()) home = Load.Ready(old)
            try {
                home = Load.Ready(source.home { if (home is Load.Loading && it.isNotEmpty()) home = Load.Ready(it) })
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (home !is Load.Ready) home = Load.Error(e.userMessage())
            }
        }
    }

    fun loadLibrary() {
        load({ library = it }) { source.library() }
    }

    fun search(text: String = query) {
        val q = text.trim()
        if (q.isEmpty()) return
        query = q
        local.addSearch(q)
        searches = local.searches()
        searchJob?.cancel()
        searchJob = load({ results = it }) { source.search(q) }
    }

    fun onPlayer(next: PlayerUi) {
        val before = playerUi
        playerUi = next
        val track = next.track ?: return
        if (next.playing && (!before.playing || before.track?.id != track.id) && history.firstOrNull()?.track?.id != track.id) {
            local.addToHistory(track, clock())
            history = local.history()
        }
        if (before.track?.id != track.id && lyricsOpen) loadLyrics()
        next.error?.takeIf { it != before.error }?.let { message = it }
    }

    fun openLyrics() {
        lyricsOpen = true
        loadLyrics()
    }

    private fun loadLyrics() {
        val track = playerUi.track ?: return
        lyricsJob?.cancel()
        lyricsJob = load({ lyrics = it }) { source.lyrics(track) }
    }

    fun toggleLike(track: Track) {
        if (!signedIn) {
            message = "Entre com sua conta para curtir."
            return
        }
        val like = track.id !in liked
        liked = if (like) liked + track.id else liked - track.id
        scope.launch {
            try {
                source.like(track.id, like)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                liked = if (like) liked - track.id else liked + track.id
                message = e.userMessage()
            }
        }
    }

    fun addToPlaylist(playlist: Card, track: Track) = act("Adicionada a ${playlist.title}") {
        source.addToPlaylist(playlist.id, track.id)
    }

    fun saveQueueAsPlaylist(title: String) {
        val ids = playerUi.queue.map { it.id }
        if (title.isBlank() || ids.isEmpty()) return
        act("Playlist criada") {
            source.createPlaylist(title.trim(), ids)
            loadLibrary()
        }
    }

    fun startRadio(track: Track) = act {
        val related = source.related(track.id).filter { it.id != track.id }
        player.play(listOf(track) + related)
    }

    fun refreshAccount() = act {
        account = source.account()
        signedIn = source.signedIn
    }

    fun onSignedIn() {
        signedIn = true
        library = Load.Idle
        refreshAccount()
        loadLikes()
        loadHome()
        loadLibrary()
    }

    fun logout() {
        player.stop()
        source.logout()
        seen.clear()
        signedIn = false
        account = null
        liked = emptySet()
        library = Load.Idle
        loadHome()
    }

    fun chooseTheme(next: String) {
        theme = next
        local.setTheme(next)
    }

    fun setAudioSettings(next: AudioSettings) {
        audio = next
        local.setAudio(next)
        player.setAudio(next)
    }

    fun clearHistory() {
        local.clearHistory()
        history = emptyList()
    }
}

/** Mensagem para a pessoa: os erros do núcleo já vêm em português. */
fun Throwable.userMessage(): String {
    val core = (this as? uniffi.yimusic_android.CoreException.App)?.reason
    return core?.takeIf { it.isNotBlank() } ?: "Não foi possível concluir. Verifique a internet e tente de novo."
}
