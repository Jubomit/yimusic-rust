package com.yimusic.mobile.core

import com.yimusic.mobile.player.Track
import org.json.JSONArray
import org.json.JSONObject

/** Leitura do JSON dos tipos do `yimusic-types` (mesmos nomes de campo do desktop). */
data class Card(val id: String, val title: String, val subtitle: String, val cover: String, val kind: String)

data class Section(val title: String, val tracks: List<Track>, val playlists: List<Card>)

data class SearchResult(val tracks: List<Track>, val videos: List<Track>, val playlists: List<Card>, val artists: List<Card>)

data class Collection(
    val id: String,
    val name: String,
    val description: String,
    val cover: String,
    val tracks: List<Track>,
    val editable: Boolean,
)

data class Artist(val name: String, val cover: String, val tracks: List<Track>, val sections: List<Section>)

data class LyricLine(val timeMs: Long, val text: String)

data class Lyrics(val synced: Boolean, val lines: List<LyricLine>)

data class AccountStatus(val connected: Boolean, val name: String, val message: String)

private fun <T> JSONArray?.items(map: (JSONObject) -> T?): List<T> =
    if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it)?.let(map) }

private fun JSONObject.text(key: String) = if (isNull(key)) "" else optString(key)

fun parseTrack(o: JSONObject): Track? {
    val id = o.text("id").takeIf { it.isNotEmpty() } ?: return null
    val seconds = o.optDouble("duration", 0.0)
    return Track(
        id = id,
        title = o.text("title"),
        artist = o.text("artist"),
        artworkUrl = o.text("cover").takeIf { it.startsWith("https://") },
        durationMs = if (seconds.isFinite() && seconds > 0) (seconds * 1000).toLong() else 0,
        album = o.text("album"),
        artistId = o.optJSONArray("artists")?.optJSONObject(0)?.text("id").orEmpty(),
    )
}

private fun tracks(o: JSONObject, key: String) = o.optJSONArray(key).items(::parseTrack)

private fun cards(o: JSONObject, key: String) = o.optJSONArray(key).items {
    Card(it.text("id").ifEmpty { it.text("browse_id") }, it.text("title"), it.text("subtitle"), it.text("cover"), it.text("kind"))
}

private fun sections(o: JSONObject) = o.optJSONArray("sections").items {
    Section(it.text("title"), tracks(it, "tracks"), cards(it, "playlists"))
}

fun parseSearch(json: String): SearchResult {
    val o = JSONObject(json)
    val artists = o.optJSONArray("artists").items {
        Card(it.text("id"), it.text("name"), "Artista", it.text("cover"), "artist")
    }
    return SearchResult(tracks(o, "tracks"), tracks(o, "videos"), cards(o, "playlists"), artists)
}

fun parseHome(json: String): List<Section> = sections(JSONObject(json))

fun parseLibrary(json: String): List<Card> = cards(JSONObject(json), "playlists")

fun parseCollection(json: String): Collection {
    val o = JSONObject(json)
    return Collection(o.text("id"), o.text("name"), o.text("description"), o.text("cover"), tracks(o, "tracks"), o.optBoolean("editable"))
}

fun parseArtist(json: String): Artist {
    val o = JSONObject(json)
    return Artist(o.text("name"), o.text("cover"), tracks(o, "tracks"), sections(o))
}

fun parseLyrics(json: String): Lyrics {
    val o = JSONObject(json)
    val lines = o.optJSONArray("lines").items {
        LyricLine((it.optDouble("time", 0.0) * 1000).toLong(), it.text("text"))
    }
    return Lyrics(o.optBoolean("synced"), lines)
}

fun parseAccount(json: String): AccountStatus {
    val o = JSONObject(json)
    return AccountStatus(
        connected = o.optBoolean("is_connected"),
        name = o.optJSONObject("account")?.text("name").orEmpty(),
        message = o.text("message"),
    )
}
