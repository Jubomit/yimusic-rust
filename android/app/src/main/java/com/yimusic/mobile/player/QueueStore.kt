package com.yimusic.mobile.player

import org.json.JSONArray
import org.json.JSONObject
import java.io.File

data class SavedQueue(val tracks: List<Track>, val index: Int, val positionMs: Long, val repeat: Repeat) {
    fun toJson(): String = JSONObject()
        .put("index", index)
        .put("positionMs", positionMs)
        .put("repeat", repeat.name)
        .put("tracks", JSONArray(tracks.take(MAX_TRACKS).map(Track::toJson)))
        .toString()

    companion object {
        private const val MAX_TRACKS = 2_000

        fun parse(text: String): SavedQueue? = try {
            val o = JSONObject(text)
            val array = o.getJSONArray("tracks")
            val tracks = (0 until array.length()).mapNotNull { Track.parse(array.getJSONObject(it)) }
            SavedQueue(
                tracks,
                o.optInt("index").coerceIn(0, maxOf(0, tracks.size - 1)),
                o.optLong("positionMs").coerceAtLeast(0),
                Repeat.entries.firstOrNull { it.name == o.optString("repeat") } ?: Repeat.OFF,
            )
        } catch (_: org.json.JSONException) {
            null
        }
    }
}

fun Track.toJson(): JSONObject = JSONObject()
    .put("id", id)
    .put("title", title)
    .put("artist", artist)
    .put("artworkUrl", artworkUrl.orEmpty())
    .put("durationMs", durationMs)
    .put("album", album)
    .put("artistId", artistId)

fun Track.Companion.parse(o: JSONObject): Track? {
    val id = o.optString("id").takeIf(::isVideoId) ?: return null
    return Track(
        id = id,
        title = o.optString("title"),
        artist = o.optString("artist"),
        artworkUrl = o.optString("artworkUrl").ifEmpty { null },
        durationMs = o.optLong("durationMs"),
        album = o.optString("album"),
        artistId = o.optString("artistId"),
    )
}

/** Fila salva no armazenamento privado do app. Gravação atômica. */
class QueueStore(dir: File) {
    // Não pode ser `session.json`: esse nome é do núcleo Rust, que o apaga ao gravar preferências.
    private val file = File(dir, "queue.json")
    private val old = File(dir, "session.json")

    fun load(): SavedQueue? = read(file) ?: read(old)

    private fun read(from: File) = runCatching { SavedQueue.parse(from.readText()) }.getOrNull()

    fun save(queue: SavedQueue) {
        runCatching {
            val temp = File(file.path + ".tmp")
            temp.writeText(queue.toJson())
            temp.renameTo(file)
        }
    }
}
