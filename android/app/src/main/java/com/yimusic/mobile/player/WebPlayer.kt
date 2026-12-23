package com.yimusic.mobile.player

import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

private const val STALL_MS = 30_000L

/** Tempo de faixa tocada antes de carregar a próxima: quem pula várias seguidas não baixa todas. */
private const val PRELOAD_AFTER_MS = 5_000L
private const val AD_LABEL = "Anúncio do YouTube"

/** Expõe o [WebEngine] e a fila como um `Player` do Media3 (notificação, fone, tela de bloqueio). */
class WebPlayer(
    context: Context,
    /** Arquivo baixado da faixa, se houver: aí quem toca é o ExoPlayer. */
    private val offline: (String) -> OfflineAudio? = { null },
) : SimpleBasePlayer(Looper.getMainLooper()), WebEngine.Listener {
    private val web = WebEngine(context, this)
    private val local = LocalEngine(context, this::onState) { fail(it) }
    private var active: Engine = web
    var settings = AudioSettings()
        private set
    val playingAd: Boolean get() = state.ad

    /** A faixa atual vem da internet, não de um arquivo baixado. */
    val streaming: Boolean get() = active === web

    /** Timer de sono: horário (elapsedRealtime) ou fim da faixa atual. */
    var sleepAt = 0L
        private set
    var sleepAtTrackEnd = false
        private set
    private val sleep = Runnable {
        sleepAt = 0
        pause()
    }

    /** `minutes` > 0 programa; 0 cancela; -1 para no fim da faixa. */
    fun setSleep(minutes: Int) {
        handler.removeCallbacks(sleep)
        sleepAt = 0
        sleepAtTrackEnd = minutes < 0
        if (minutes > 0) {
            sleepAt = SystemClock.elapsedRealtime() + minutes * 60_000L
            handler.postDelayed(sleep, minutes * 60_000L)
        }
    }

    fun apply(next: AudioSettings) {
        settings = next
        web.apply(next)
        local.apply(next)
    }

    private val queue = PlayQueue()
    private val log = DebugLog(context)
    private val handler = Handler(Looper.getMainLooper())

    private var wantPlaying = false
    private var prepared = false
    private var repeat = Repeat.OFF
    private var state = EngineState()
    private var started = false
    private var endHandled = false
    private var resumeAtMs = 0L
    private var lastLog = 0L
    private var failures = 0
    private var retried: Long? = null
    /** Entrada da fila que está aberta na WebView. */
    private var loadedKey: Long? = null
    private var error: String? = null
    /** Última faixa pré-carregada: cada uma é tentada uma vez só. */
    private var preloaded: String? = null

    private val stall = Runnable {
        if (wantPlaying && !started) fail("O player do YouTube Music não respondeu.")
    }

    private var playlist: List<MediaItemData> = emptyList()
    private var playlistKey: Any? = null

    /** A lista do Media3 só é refeita quando a fila, a faixa, a duração dela ou o anúncio mudam. */
    private fun playlist(): List<MediaItemData> {
        val key = listOf(queue.version, queue.current?.key, state.durationMs, state.ad)
        if (key != playlistKey) {
            playlist = queue.entries.map { entry ->
                val t = entry.track
                val duration = if (entry.key == queue.current?.key && state.durationMs > 0) state.durationMs else t.durationMs
                val item = t.toMediaItem()
                // Só o que a notificação mostra muda: a faixa em si (`MediaItem`) segue com o artista.
                val ad = state.ad && entry.key == queue.current?.key
                MediaItemData.Builder(entry.key)
                    .setMediaItem(item)
                    .setMediaMetadata(if (ad) item.mediaMetadata.buildUpon().setArtist(AD_LABEL).build() else null)
                    .setDurationUs(if (duration > 0) duration * 1000 else C.TIME_UNSET)
                    .setIsSeekable(true)
                    .build()
            }
            playlistKey = key
        }
        return playlist
    }

    override fun getState(): State {
        val playlist = playlist()
        val playbackState = playbackState(
            hasItems = playlist.isNotEmpty(),
            prepared = prepared,
            failed = error != null,
            ended = endHandled && queue.indexAfterEnd(repeat) == null,
            // Durante o anúncio a página já toca: mostrar "carregando" esconderia o pausar.
            loading = wantPlaying && (state.buffering || (!started && !(state.ad && state.playing))),
        )
        val position = if (started) state.positionMs else resumeAtMs
        val advancing = started && wantPlaying && state.playing && !state.ad
        return State.Builder()
            .setAvailableCommands(COMMANDS)
            .setPlaylist(playlist)
            .setCurrentMediaItemIndex(if (playlist.isEmpty()) C.INDEX_UNSET else queue.index)
            .setPlayWhenReady(wantPlaying, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setPlaybackState(playbackState)
            .setRepeatMode(repeat.ordinal)
            .setShuffleModeEnabled(queue.shuffled)
            .setContentPositionMs(
                if (advancing) PositionSupplier.getExtrapolating(position, settings.rate)
                else PositionSupplier.getConstant(position),
            )
            .setPlayerError(error?.let { PlaybackException(it, null, PlaybackException.ERROR_CODE_REMOTE_ERROR) })
            .build()
    }

    private fun loadCurrent(startMs: Long = 0) {
        error = null
        val entry = queue.current ?: return active.stop()
        state = EngineState()
        started = false
        endHandled = false
        resumeAtMs = startMs
        if (!prepared) return
        log.add("carregando idx=${queue.index} id=${entry.track.id}")
        loadedKey = entry.key
        handler.removeCallbacks(stall)
        preloaded = null
        val file = offline(entry.track.id)
        if (file != null) {
            if (active !== local) web.stop()
            active = local
            local.load(entry.track.id, file, wantPlaying)
        } else {
            if (active !== web) local.stop()
            active = web
            web.load(entry.track.id, wantPlaying)
            handler.postDelayed(stall, STALL_MS)
        }
    }

    private fun preloadNext() {
        val next = queue.indexAfterEnd(if (repeat == Repeat.ONE) Repeat.OFF else repeat)?.let { queue.entries[it].track.id }
        if (next == preloaded) return
        preloaded = next
        if (next == null || next == queue.current?.track?.id || offline(next) != null) web.dropPreload() else web.preload(next)
    }

    /** Pouca memória: a próxima faixa carrega só na vez dela. */
    fun dropPreload() = web.dropPreload()

    /** Faixa com problema: avisa e segue, sem rodar a fila inteira em falhas seguidas. */
    private fun fail(message: String) {
        log.add("falha: $message")
        failures++
        val next = queue.indexAfterEnd(if (repeat == Repeat.ONE) Repeat.OFF else repeat)
        if (next != null && failures < 3) {
            queue.jumpTo(next)
            loadCurrent()
        } else {
            handler.removeCallbacks(stall)
            error = message
            wantPlaying = false
            // A página ficou quebrada: o próximo play recarrega a faixa de onde parou.
            if (started) resumeAtMs = this.state.positionMs
            started = false
            loadedKey = null
            retried = null
            failures = 0
            active.pause()
        }
        invalidateState()
    }

    override fun onState(state: EngineState) {
        val current = queue.current ?: return
        if (error != null || state.videoId != current.track.id || endHandled) return
        if (state.unavailable) return fail(state.error)
        val before = this.state
        val quiet = started && wantPlaying && onlyAdvanced(before, state, contentPosition)
        this.state = state
        if (state.ended) {
            endHandled = true
            val next = queue.indexAfterEnd(repeat).takeUnless { sleepAtTrackEnd }
            if (sleepAtTrackEnd) sleepAtTrackEnd = false
            if (next != null) {
                queue.jumpTo(next)
                loadCurrent()
            } else {
                wantPlaying = false
            }
        } else if (state.ad) {
            // Anúncio não conta como começo da faixa; o relógio de travamento segue parado.
            handler.removeCallbacks(stall)
            // Anúncio que nasce parado trava a faixa. Só no começo: depois disso, pausa é pausa.
            if (wantPlaying && !state.playing && !state.buffering && state.positionMs < 1_000) active.play()
        } else if (!started) {
            if (state.playing && !state.buffering) {
                started = true
                failures = 0
                handler.removeCallbacks(stall)
                if (resumeAtMs > 0) {
                    active.seek(resumeAtMs)
                    // Até a página confirmar o pulo, a barra já fica no ponto certo em vez de passar pelo zero.
                    this.state = state.copy(positionMs = resumeAtMs)
                }
                if (!wantPlaying) active.pause()
            } else if (wantPlaying && state.durationMs > 0 && !state.buffering) {
                active.play()
            }
        } else if (wantPlaying && isExternalPause(before, state)) {
            log.add("pausa vinda da página em ${state.positionMs / 1000}s")
            wantPlaying = false
        } else if (wantPlaying && !state.playing && !state.buffering && state.positionMs == 0L) {
            active.play()
        } else if (state.playing) {
            wantPlaying = true
        }
        if (started && state.playing && !state.ad && state.positionMs >= PRELOAD_AFTER_MS) preloadNext()
        if (SystemClock.elapsedRealtime() - lastLog > 10_000) {
            lastLog = SystemClock.elapsedRealtime()
            log.add("idx=${queue.index} id=${state.videoId} playing=${state.playing} pos=${state.positionMs / 1000} dur=${state.durationMs / 1000} ad=${state.ad}")
        }
        if (!quiet) invalidateState()
    }

    override fun onMediaAction(action: String) {
        when (action) {
            "play" -> play()
            "pause" -> pause()
            "next" -> seekToNext()
            "previous" -> seekToPrevious()
        }
    }

    override fun onBroken() {
        if (error != null) return
        val entry = queue.current ?: return
        if (retried != entry.key) {
            retried = entry.key
            log.add("player com erro; recarregando idx=${queue.index}")
            loadCurrent(state.positionMs)
            invalidateState()
        } else {
            fail("O YouTube não conseguiu tocar esta faixa.")
        }
    }

    override fun onEngineLost() {
        log.add("WebView encerrada pelo sistema; recarregando")
        loadedKey = null
        // Com erro na tela, só o próximo play recarrega.
        if (error != null) return
        loadCurrent(state.positionMs)
        invalidateState()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        log.add("playWhenReady=$playWhenReady")
        wantPlaying = playWhenReady
        if (playWhenReady) {
            error = null
            if (endHandled) loadCurrent() else if (loadedKey == queue.current?.key) active.play() else if (prepared) loadCurrent(resumeAtMs)
        } else {
            active.pause()
            // A página avisa a posição uma vez por segundo; sem isto a barra voltaria até lá ao pausar.
            state = state.copy(playing = false, positionMs = if (started && !state.ad) contentPosition else state.positionMs)
        }
        // Primeiro play de uma fila restaurada: o controlador não chama prepare().
        if (playWhenReady && !prepared && queue.current != null) {
            prepared = true
            loadCurrent(resumeAtMs)
        }
        return done()
    }

    override fun handlePrepare(): ListenableFuture<*> {
        if (!prepared) {
            prepared = true
            loadCurrent(resumeAtMs)
        }
        return done()
    }

    override fun handleStop(): ListenableFuture<*> {
        prepared = false
        wantPlaying = false
        handler.removeCallbacks(stall)
        resumeAtMs = state.positionMs
        started = false
        loadedKey = null
        active.stop()
        return done()
    }

    /** Fila, posição e modos, para voltar de onde parou. */
    fun snapshot() = SavedQueue(
        tracks = queue.entries.map { it.track },
        index = queue.index,
        positionMs = if (started && !state.ad) state.positionMs else resumeAtMs,
        repeat = repeat,
    )

    /** Devolve a fila salva, parada: nada é carregado até o primeiro play. */
    fun restore(saved: SavedQueue) {
        if (queue.current != null || saved.tracks.isEmpty()) return
        queue.set(saved.tracks, saved.index)
        repeat = saved.repeat
        resumeAtMs = saved.positionMs
        invalidateState()
    }

    override fun handleRelease(): ListenableFuture<*> {
        handler.removeCallbacksAndMessages(null)
        web.release()
        local.release()
        return done()
    }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        val position = if (positionMs == C.TIME_UNSET) 0 else positionMs
        if (mediaItemIndex != C.INDEX_UNSET && (mediaItemIndex != queue.index || endHandled)) {
            queue.jumpTo(mediaItemIndex)
            loadCurrent(position)
        } else if (started) {
            active.seek(position)
            state = state.copy(positionMs = position)
        } else {
            resumeAtMs = position
        }
        return done()
    }

    override fun handleSetRepeatMode(repeatMode: Int): ListenableFuture<*> {
        repeat = Repeat.entries.getOrElse(repeatMode) { Repeat.OFF }
        return done()
    }

    override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean): ListenableFuture<*> {
        queue.setShuffle(shuffleModeEnabled)
        return done()
    }

    override fun handleSetMediaItems(mediaItems: List<MediaItem>, startIndex: Int, startPositionMs: Long): ListenableFuture<*> {
        queue.set(mediaItems.map { it.toTrack() }, if (startIndex == C.INDEX_UNSET) 0 else startIndex)
        loadCurrent(if (startPositionMs == C.TIME_UNSET) 0 else startPositionMs)
        return done()
    }

    override fun handleAddMediaItems(index: Int, mediaItems: List<MediaItem>): ListenableFuture<*> {
        val wasEmpty = queue.current == null
        queue.add(index, mediaItems.map { it.toTrack() })
        if (wasEmpty) loadCurrent()
        return done()
    }

    override fun handleRemoveMediaItems(fromIndex: Int, toIndex: Int): ListenableFuture<*> {
        if (queue.remove(fromIndex, toIndex)) loadCurrent()
        return done()
    }

    override fun handleMoveMediaItems(fromIndex: Int, toIndex: Int, newIndex: Int): ListenableFuture<*> {
        queue.move(fromIndex, toIndex, newIndex)
        return done()
    }

    private fun done(): ListenableFuture<*> = Futures.immediateVoidFuture()

    private companion object {
        val COMMANDS: Player.Commands = Player.Commands.Builder()
            .addAll(
                Player.COMMAND_PLAY_PAUSE, Player.COMMAND_PREPARE, Player.COMMAND_STOP,
                Player.COMMAND_SEEK_TO_DEFAULT_POSITION, Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM, Player.COMMAND_SEEK_TO_PREVIOUS,
                Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, Player.COMMAND_SEEK_TO_NEXT,
                Player.COMMAND_SEEK_TO_MEDIA_ITEM, Player.COMMAND_SEEK_BACK, Player.COMMAND_SEEK_FORWARD,
                Player.COMMAND_SET_REPEAT_MODE, Player.COMMAND_SET_SHUFFLE_MODE, Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                Player.COMMAND_GET_TIMELINE, Player.COMMAND_GET_METADATA,
                Player.COMMAND_SET_MEDIA_ITEM, Player.COMMAND_CHANGE_MEDIA_ITEMS, Player.COMMAND_RELEASE,
            )
            .build()
    }
}

fun Track.toMediaItem(): MediaItem = MediaItem.Builder()
    .setMediaId(id)
    .setMediaMetadata(
        MediaMetadata.Builder()
            .setTitle(title)
            .setArtist(artist)
            .setAlbumTitle(album)
            .setExtras(Bundle().apply { putString("artistId", artistId) })
            .setArtworkUri(artworkUrl?.let(Uri::parse))
            .setDurationMs(durationMs.takeIf { it > 0 })
            .build(),
    )
    .build()

fun MediaItem.toTrack() = Track(
    id = mediaId,
    title = mediaMetadata.title?.toString().orEmpty(),
    artist = mediaMetadata.artist?.toString().orEmpty(),
    artworkUrl = mediaMetadata.artworkUri?.toString(),
    durationMs = mediaMetadata.durationMs ?: 0,
    album = mediaMetadata.albumTitle?.toString().orEmpty(),
    artistId = mediaMetadata.extras?.getString("artistId").orEmpty(),
)
