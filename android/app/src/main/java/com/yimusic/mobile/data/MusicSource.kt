package com.yimusic.mobile.data

import com.yimusic.mobile.core.AccountStatus
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.core.Lyrics
import com.yimusic.mobile.core.SearchResult
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.core.parseAccount
import com.yimusic.mobile.core.parseArtist
import com.yimusic.mobile.core.parseCollection
import com.yimusic.mobile.core.parseHome
import com.yimusic.mobile.core.parseLibrary
import com.yimusic.mobile.core.parseLyrics
import com.yimusic.mobile.core.parseSearch
import com.yimusic.mobile.core.parseTrack
import com.yimusic.mobile.player.Track
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import uniffi.yimusic_android.Core
import uniffi.yimusic_android.HomeFirst

/** O que a interface precisa do catálogo. Os testes usam uma versão falsa. */
interface MusicSource {
    val signedIn: Boolean
    /** `onFirst` recebe o começo do Início, antes de o resto chegar. */
    suspend fun home(onFirst: (List<Section>) -> Unit = {}): List<Section>

    /** O último Início carregado, para abrir o app sem esperar a rede. */
    suspend fun savedHome(): List<Section> = emptyList()
    suspend fun search(query: String): SearchResult
    suspend fun library(): List<Card>
    suspend fun liked(): Collection
    suspend fun playlist(id: String): Collection
    suspend fun album(id: String): Collection
    suspend fun artist(id: String): Artist
    suspend fun related(videoId: String): List<Track>
    suspend fun lyrics(track: Track): Lyrics
    suspend fun account(): AccountStatus
    suspend fun like(videoId: String, like: Boolean)
    suspend fun addToPlaylist(playlistId: String, videoId: String)
    suspend fun createPlaylist(title: String, videoIds: List<String>)
    suspend fun importCookie(cookie: String)
    fun logout()
}

class CoreSource(private val homeFile: File?, private val core: () -> Core) : MusicSource {
    /** Muda ao sair da conta: um Início que ainda estava chegando não é gravado depois. */
    private var homeOwner = 0

    private suspend fun <T> io(block: suspend Core.() -> T): T = withContext(Dispatchers.IO) { core().block() }

    override val signedIn: Boolean get() = core().hasSession()

    override suspend fun home(onFirst: (List<Section>) -> Unit): List<Section> {
        val owner = homeOwner
        return coroutineScope {
            val first = object : HomeFirst {
                override fun show(json: String) {
                    val sections = parseHome(json)
                    launch(Dispatchers.Main) { onFirst(sections) }
                }
            }
            io {
                val json = home(first)
                parseHome(json).also { if (it.isNotEmpty()) saveHome(json, owner) }
            }
        }
    }

    @Synchronized
    private fun saveHome(json: String, owner: Int) {
        val file = homeFile ?: return
        if (owner != homeOwner) return
        runCatching {
            val temp = File(file.path + ".tmp")
            temp.writeText(json)
            temp.renameTo(file)
        }
    }

    @Synchronized
    private fun forgetHome() {
        homeOwner++
        homeFile?.delete()
    }

    override suspend fun savedHome(): List<Section> = withContext(Dispatchers.IO) {
        runCatching { parseHome(homeFile!!.readText()) }.getOrDefault(emptyList())
    }

    override suspend fun search(query: String) = io { parseSearch(search(query)) }
    override suspend fun library() = io { parseLibrary(library()) }
    override suspend fun liked() = io { parseCollection(liked()) }
    override suspend fun playlist(id: String) = io { parseCollection(playlist(id)) }
    override suspend fun album(id: String) = io { parseCollection(album(id)) }
    override suspend fun artist(id: String) = io { parseArtist(artist(id)) }

    override suspend fun related(videoId: String) = io {
        val tracks = JSONObject(related(videoId)).optJSONArray("tracks")
        if (tracks == null) emptyList() else (0 until tracks.length()).mapNotNull { parseTrack(tracks.getJSONObject(it)) }
    }

    override suspend fun lyrics(track: Track) = io {
        parseLyrics(lyrics(track.id, track.title, track.artist, track.album, track.durationMs / 1000.0))
    }

    override suspend fun account() = io { parseAccount(accountStatus()) }
    override suspend fun like(videoId: String, like: Boolean) = io { like(videoId, like) }
    override suspend fun addToPlaylist(playlistId: String, videoId: String) = io { playlistAdd(playlistId, videoId, false) }
    override suspend fun createPlaylist(title: String, videoIds: List<String>) = io { playlistCreate(title, videoIds); Unit }
    override suspend fun importCookie(cookie: String) = io { importCookie(cookie); Unit }
    override fun logout() {
        forgetHome()
        core().logout()
    }
}
