package com.yimusic.mobile.data

import com.yimusic.mobile.core.parseTrack
import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.Track
import org.json.JSONArray
import org.json.JSONObject

/** Armazenamento de preferências (o `store` do núcleo, com as chaves do desktop). */
interface KeyValue {
    fun get(key: String): String
    fun set(key: String, value: String)
}

data class HistoryItem(val track: Track, val playedAt: Long)

private const val MAX_HISTORY = 100
private const val MAX_SEARCHES = 8

private fun Track.toCoreJson(): JSONObject = JSONObject()
    .put("id", id)
    .put("title", title)
    .put("artist", artist)
    .put("album", album)
    .put("duration", durationMs / 1000.0)
    .put("cover", artworkUrl.orEmpty())
    .apply {
        if (artistId.isNotEmpty()) put("artists", JSONArray().put(JSONObject().put("name", artist).put("id", artistId)))
    }

/** Histórico, buscas, tema e áudio, no mesmo formato gravado pelo desktop. */
class LocalData(private val store: KeyValue) {
    private fun array(key: String) = runCatching { JSONArray(store.get(key)) }.getOrDefault(JSONArray())
    private fun prefs() = runCatching { JSONObject(store.get("prefs")) }.getOrDefault(JSONObject())

    fun history(): List<HistoryItem> = array("history").let { a ->
        (0 until a.length()).mapNotNull { i ->
            val o = a.optJSONObject(i) ?: return@mapNotNull null
            parseTrack(o)?.let { HistoryItem(it, o.optDouble("played_at", o.optDouble("playedAt", 0.0)).toLong()) }
        }
    }

    fun addToHistory(track: Track, now: Long) {
        val old = array("history")
        val next = JSONArray().put(track.toCoreJson().put("played_at", now).put("position", 0))
        for (i in 0 until old.length()) {
            val o = old.optJSONObject(i) ?: continue
            if (o.optString("id") != track.id && next.length() < MAX_HISTORY) next.put(o)
        }
        store.set("history", next.toString())
    }

    fun clearHistory() = store.set("history", "[]")

    fun searches(): List<String> = array("search_history").let { a -> (0 until a.length()).map(a::optString) }

    fun addSearch(query: String) {
        val next = (listOf(query) + searches().filter { !it.equals(query, ignoreCase = true) }).take(MAX_SEARCHES)
        store.set("search_history", JSONArray(next).toString())
    }

    fun theme(): String = store.get("theme").trim('"').takeIf { it in THEMES } ?: "auto"

    fun setTheme(theme: String) {
        if (theme in THEMES) store.set("theme", "\"$theme\"")
    }

    fun audio(): AudioSettings {
        val p = prefs()
        val gains = p.optJSONArray("eqGains")
        fun num(key: String, fallback: Double) = p.optDouble(key, fallback).takeIf(Double::isFinite) ?: fallback
        return AudioSettings(
            eq = List(5) { (gains?.optDouble(it, 0.0) ?: 0.0).coerceIn(-12.0, 12.0).toFloat() },
            preamp = num("eqPreamp", 0.0).coerceIn(-12.0, 12.0).toFloat(),
            normalize = p.optBoolean("normalize", true),
            rate = num("rate", 1.0).coerceIn(0.5, 2.0).toFloat(),
            compressor = p.optBoolean("compressor", false),
        )
    }

    /** Mantém as demais preferências que o desktop grava no mesmo objeto. */
    fun setAudio(settings: AudioSettings) {
        val p = prefs()
            .put("eqGains", JSONArray(settings.eq.map { it.toDouble() }))
            .put("eqPreamp", settings.preamp.toDouble())
            .put("normalize", settings.normalize)
            .put("rate", settings.rate.toDouble())
            .put("compressor", settings.compressor)
        store.set("prefs", p.toString())
    }

    companion object {
        val THEMES = listOf("auto", "dark", "light", "oled", "sunset")
    }
}
