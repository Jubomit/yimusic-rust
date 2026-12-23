package com.yimusic.mobile.ui

import com.yimusic.mobile.core.AccountStatus
import com.yimusic.mobile.core.Artist
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.core.Collection
import com.yimusic.mobile.core.LyricLine
import com.yimusic.mobile.core.Lyrics
import com.yimusic.mobile.core.SearchResult
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.data.KeyValue
import com.yimusic.mobile.data.MusicSource
import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.Track

class MemoryStore : KeyValue {
    val map = mutableMapOf<String, String>()
    override fun get(key: String) = map[key] ?: "null"
    override fun set(key: String, value: String) {
        map[key] = value
    }
}

class FakeSource : MusicSource {
    override var signedIn = false
    var fail = false
    var likeFails = false
    private fun check() {
        if (fail) throw RuntimeException("falhou")
    }

    var saved = emptyList<Section>()
    var first = emptyList<Section>()
    override suspend fun savedHome() = saved
    override suspend fun home(onFirst: (List<Section>) -> Unit): List<Section> {
        onFirst(first)
        check()
        return listOf(Section("Para você", listOf(Track("aaaaaa", "Primeira", "A"), Track("bbbbbb", "Segunda", "B")), emptyList()))
    }

    override suspend fun search(query: String): SearchResult {
        check()
        return SearchResult(listOf(Track("cccccc", "Achada $query", "C")), emptyList(), emptyList(), emptyList())
    }

    var libraryCalls = 0
    override suspend fun library() = listOf(Card("PL1", "Minha lista", "2 músicas", "", "playlist")).also { libraryCalls++ }
    override suspend fun liked() = Collection("LM", "Curtidas", "", "", listOf(Track("dddddd", "Curtida", "D")), false)
    var playlistCalls = 0
    override suspend fun playlist(id: String): Collection {
        playlistCalls++
        return Collection(id, "Lista", "", "", listOf(Track("eeeeee", "Da lista", "E")), true)
    }
    override suspend fun album(id: String) = playlist(id)
    override suspend fun artist(id: String) = Artist("Artista", "", emptyList(), emptyList())
    override suspend fun related(videoId: String) = listOf(Track("ffffff", "Parecida", "F"))
    override suspend fun lyrics(track: Track) = Lyrics(true, listOf(LyricLine(0, "um"), LyricLine(1000, "dois")))
    override suspend fun account() = AccountStatus(signedIn, "Pessoa", "")
    override suspend fun like(videoId: String, like: Boolean) {
        if (likeFails) throw RuntimeException("sem rede")
    }
    override suspend fun addToPlaylist(playlistId: String, videoId: String) = check()
    override suspend fun createPlaylist(title: String, videoIds: List<String>) = check()
    override suspend fun importCookie(cookie: String) = check()
    override fun logout() {
        signedIn = false
    }
}

class FakePlayer : PlayerControls {
    val calls = mutableListOf<String>()
    var played: List<Track> = emptyList()
    override fun play(tracks: List<Track>, start: Int, shuffle: Boolean) {
        played = tracks
        calls += "play $start $shuffle"
    }
    override fun playNext(track: Track) { calls += "playNext ${track.id}" }
    override fun addToQueue(tracks: List<Track>) { calls += "add ${tracks.size}" }
    override fun toggle() { calls += "toggle" }
    override fun pause() { calls += "pause" }
    override fun next() { calls += "next" }
    override fun previous() { calls += "previous" }
    override fun seek(positionMs: Long) { calls += "seek $positionMs" }
    override fun jumpTo(index: Int) { calls += "jump $index" }
    override fun remove(index: Int) { calls += "remove $index" }
    override fun move(from: Int, to: Int) { calls += "move $from $to" }
    override fun cycleRepeat() { calls += "repeat" }
    override fun toggleShuffle() { calls += "shuffle" }
    override fun setAudio(settings: AudioSettings) { calls += "audio ${settings.compressor}" }
    override fun stop() { calls += "stop" }
    override fun setSleep(minutes: Int) { calls += "sleep $minutes" }
}
