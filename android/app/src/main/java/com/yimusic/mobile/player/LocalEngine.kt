package com.yimusic.mobile.player

import android.content.Context
import android.media.audiofx.Equalizer
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import java.io.File
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.log10
import kotlin.math.min
import kotlin.math.pow

/** Arquivo baixado e a loudness medida (para normalizar). */
data class OfflineAudio(val path: String, val lkfs: Double?)

private const val TARGET_LKFS = -14.0
private val BAND_HZ = floatArrayOf(60f, 250f, 1_000f, 4_000f, 14_000f)

/** Ganho linear de pré-amp + normalização; só atenua, para não distorcer. */
fun localGain(settings: AudioSettings, lkfs: Double?): Float {
    val normalize = if (settings.normalize && lkfs != null) min(0.0, TARGET_LKFS - lkfs) else 0.0
    val db = settings.preamp + normalize
    return (settings.volume * min(1.0, 10.0.pow(db / 20.0))).toFloat().coerceIn(0f, 1f)
}

/** Faixas baixadas tocam no ExoPlayer: sem internet e sem WebView. Só na thread principal. */
class LocalEngine(
    private val context: Context,
    private val onState: (EngineState) -> Unit,
    private val onFail: (String) -> Unit,
) : Engine {
    override var settings = AudioSettings()
    private var player: ExoPlayer? = null
    private var equalizer: Equalizer? = null
    private var videoId = ""
    private var lkfs: Double? = null
    private var endSent = false
    private val handler = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            publish()
            handler.postDelayed(this, 500)
        }
    }

    fun load(id: String, audio: OfflineAudio, play: Boolean) {
        videoId = id
        lkfs = audio.lkfs
        endSent = false
        val p = player ?: create().also { player = it }
        p.setMediaItem(MediaItem.fromUri(Uri.fromFile(File(audio.path))))
        p.playWhenReady = play
        p.prepare()
        apply(settings)
        handler.removeCallbacks(tick)
        handler.post(tick)
    }

    private fun create(): ExoPlayer {
        val attributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()
        val p = ExoPlayer.Builder(context)
            .setAudioAttributes(attributes, true)
            .setWakeMode(C.WAKE_MODE_LOCAL)
            .build()
        p.addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) = publish()
            override fun onIsPlayingChanged(isPlaying: Boolean) = publish()
            override fun onPlayerError(error: PlaybackException) = onFail("Não foi possível tocar o arquivo baixado.")
            override fun onAudioSessionIdChanged(audioSessionId: Int) = buildEqualizer(audioSessionId)
        })
        buildEqualizer(p.audioSessionId)
        return p
    }

    private fun buildEqualizer(session: Int) {
        equalizer?.release()
        // Alguns aparelhos não oferecem o efeito: a música toca sem EQ.
        equalizer = if (session == C.AUDIO_SESSION_ID_UNSET) null else runCatching { Equalizer(0, session) }.getOrNull()
        applyEqualizer()
    }

    private fun applyEqualizer() {
        val eq = equalizer ?: return
        runCatching {
            val (low, high) = eq.bandLevelRange
            for (band in 0 until eq.numberOfBands) {
                val hz = eq.getCenterFreq(band.toShort()) / 1000f
                // A banda do aparelho recebe o ganho da banda do app mais próxima.
                val nearest = BAND_HZ.indices.minBy { abs(ln(BAND_HZ[it] / hz)) }
                val level = (settings.eq[nearest] * 100).toInt().coerceIn(low.toInt(), high.toInt())
                eq.setBandLevel(band.toShort(), level.toShort())
            }
            eq.enabled = settings.eq.any { it != 0f }
        }
    }

    private fun publish() {
        val p = player ?: return
        val ended = p.playbackState == Player.STATE_ENDED
        if (ended && endSent) return
        endSent = ended
        onState(
            EngineState(
                videoId = videoId,
                playing = p.playWhenReady && p.playbackState == Player.STATE_READY,
                positionMs = p.currentPosition.coerceAtLeast(0),
                durationMs = p.duration.takeIf { it > 0 } ?: 0,
                buffering = p.playbackState == Player.STATE_BUFFERING,
                ended = ended,
            ),
        )
    }

    override fun play() {
        player?.play()
    }

    override fun pause() {
        player?.pause()
    }

    override fun seek(ms: Long) {
        endSent = false
        player?.seekTo(ms)
    }

    override fun apply(next: AudioSettings) {
        settings = next
        player?.volume = localGain(next, lkfs)
        player?.setPlaybackSpeed(next.rate)
        applyEqualizer()
    }

    override fun stop() {
        handler.removeCallbacks(tick)
        player?.stop()
        player?.clearMediaItems()
    }

    override fun release() {
        stop()
        equalizer?.release()
        equalizer = null
        player?.release()
        player = null
    }
}
