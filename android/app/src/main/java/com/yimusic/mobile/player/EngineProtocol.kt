package com.yimusic.mobile.player

import androidx.media3.common.Player
import org.json.JSONObject

/** Estado enviado pelo preload.js (mesmo formato do `PlayerState` do Rust). */
data class EngineState(
    val videoId: String = "",
    val playing: Boolean = false,
    val positionMs: Long = 0,
    val durationMs: Long = 0,
    val buffering: Boolean = false,
    val ad: Boolean = false,
    val ended: Boolean = false,
    val unavailable: Boolean = false,
    val error: String = "",
) {
    companion object {
        fun parse(json: String): EngineState? = try {
            val o = JSONObject(json)
            fun ms(key: String): Long {
                val s = o.optDouble(key, 0.0)
                return if (s.isFinite() && s > 0) (s * 1000).toLong() else 0
            }
            EngineState(
                videoId = o.optString("videoId").takeIf(::isVideoId) ?: "",
                playing = o.optBoolean("playing"),
                positionMs = ms("currentTime"),
                durationMs = ms("duration"),
                buffering = o.optBoolean("buffering"),
                ad = o.optBoolean("ad"),
                ended = o.optBoolean("ended"),
                unavailable = o.optBoolean("unavailable"),
                error = o.optString("error").take(200),
            )
        } catch (_: org.json.JSONException) {
            null
        }
    }
}

/** Estado do `Player` do Media3, que só aceita erro (`failed`) com o player parado. */
internal fun playbackState(hasItems: Boolean, prepared: Boolean, failed: Boolean, ended: Boolean, loading: Boolean): Int =
    when {
        !hasItems || !prepared || failed -> Player.STATE_IDLE
        ended -> Player.STATE_ENDED
        loading -> Player.STATE_BUFFERING
        else -> Player.STATE_READY
    }

/**
 * Pausa vinda de fora (ligação, outro app tomando o áudio): a mesma mídia estava
 * tocando e parou no mesmo ponto. A volta de um anúncio para a música também para,
 * mas recomeça do zero, e aí o certo é mandar tocar de novo.
 */
fun isExternalPause(before: EngineState, now: EngineState): Boolean =
    before.playing && !before.ad && !now.ad && !now.playing && !now.buffering &&
        now.positionMs > 0 && kotlin.math.abs(now.positionMs - before.positionMs) < 3_000 &&
        now.positionMs < now.durationMs - 1_500

/** Só a posição andou, e perto do que o `Player` já calcula sozinho: nada a publicar. */
fun onlyAdvanced(before: EngineState, now: EngineState, shownMs: Long): Boolean =
    now.playing && !now.ad && before.copy(positionMs = now.positionMs) == now &&
        kotlin.math.abs(shownMs - now.positionMs) < 500

data class AudioSettings(
    val volume: Float = 1f,
    val normalize: Boolean = true,
    val rate: Float = 1f,
    val compressor: Boolean = false,
    val visualizer: Boolean = false,
) {
    fun toJson(autoplay: Boolean): JSONObject = JSONObject()
        .put("volume", volume.toDouble())
        .put("normalize", normalize)
        .put("rate", rate.toDouble())
        .put("compressor", compressor)
        .put("visualizer", visualizer)
        .put("autoplay", autoplay)
}
