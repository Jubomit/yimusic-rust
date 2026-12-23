package com.yimusic.mobile.ui

import android.content.ComponentName
import android.content.Context
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.MoreExecutors
import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.PlaybackService
import com.yimusic.mobile.player.Repeat
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.player.toMediaItem
import com.yimusic.mobile.player.toTrack

/** Controles da interface sobre o `MediaController` do [PlaybackService]. */
class ServicePlayer(context: Context, private val onChange: (PlayerUi) -> Unit) : PlayerControls {
    private var controller: MediaController? = null
    private val pending = mutableListOf<(MediaController) -> Unit>()
    private var audio: AudioSettings? = null
    private var queue: List<Track> = emptyList()

    private val future = MediaController.Builder(
        context,
        SessionToken(context, ComponentName(context, PlaybackService::class.java)),
    ).buildAsync()

    init {
        future.addListener({
            val c = runCatching { future.get() }.getOrNull() ?: return@addListener
            controller = c
            c.addListener(object : Player.Listener {
                override fun onEvents(player: Player, events: Player.Events) {
                    if (events.contains(Player.EVENT_TIMELINE_CHANGED)) readQueue(c)
                    publish()
                }
            })
            audio?.let(::applyAudio)
            readQueue(c)
            pending.forEach { it(c) }
            pending.clear()
            publish()
        }, MoreExecutors.directExecutor())
    }

    private fun readQueue(c: MediaController) {
        queue = (0 until c.mediaItemCount).map { c.getMediaItemAt(it).toTrack() }
    }

    /** Também chamado a cada meio segundo, para a posição andar. */
    fun publish() {
        val c = controller ?: return
        onChange(
            PlayerUi(
                queue = queue,
                index = c.currentMediaItemIndex,
                playing = c.playWhenReady && c.playbackState == Player.STATE_READY,
                buffering = c.playWhenReady && c.playbackState == Player.STATE_BUFFERING,
                positionMs = c.currentPosition.coerceAtLeast(0),
                durationMs = c.duration.takeIf { it > 0 } ?: queue.getOrNull(c.currentMediaItemIndex)?.durationMs ?: 0,
                repeat = Repeat.entries.getOrElse(c.repeatMode) { Repeat.OFF },
                shuffle = c.shuffleModeEnabled,
                error = c.playerError?.message,
                ad = PlaybackService.current?.playingAd == true,
                nextIndex = c.nextMediaItemIndex,
                // Passados alguns segundos, "anterior" recomeça a própria faixa.
                previousIndex = if (c.hasPreviousMediaItem() && c.currentPosition <= c.maxSeekToPreviousPosition) {
                    c.previousMediaItemIndex
                } else {
                    c.currentMediaItemIndex
                },
            ),
        )
    }

    fun release() = MediaController.releaseFuture(future)

    private fun run(block: (MediaController) -> Unit) {
        controller?.let(block) ?: pending.add(block)
    }

    override fun play(tracks: List<Track>, start: Int, shuffle: Boolean) = run { c ->
        if (tracks.isEmpty()) return@run
        val first = if (shuffle) tracks.indices.random() else start
        // Antes da lista: assim a fila inteira é embaralhada, não só o que vem depois da sorteada.
        c.shuffleModeEnabled = shuffle
        c.setMediaItems(tracks.map { it.toMediaItem() }, first, 0)
        c.prepare()
        c.play()
    }

    override fun playNext(track: Track) = run { c ->
        if (c.mediaItemCount == 0) play(listOf(track), 0, false) else c.addMediaItem(c.currentMediaItemIndex + 1, track.toMediaItem())
    }

    override fun addToQueue(tracks: List<Track>) = run { c ->
        if (c.mediaItemCount == 0) play(tracks, 0, false) else c.addMediaItems(tracks.map { it.toMediaItem() })
    }

    override fun toggle() = run { c ->
        if (c.playWhenReady) {
            c.pause()
        } else {
            c.prepare()
            c.play()
        }
    }

    override fun pause() = run { it.pause() }
    override fun next() = run { it.seekToNext() }
    override fun previous() = run { it.seekToPrevious() }
    override fun seek(positionMs: Long) = run { it.seekTo(positionMs) }

    override fun jumpTo(index: Int) = run { c ->
        c.seekTo(index, 0)
        c.prepare()
        c.play()
    }

    override fun remove(index: Int) = run { it.removeMediaItem(index) }
    override fun move(from: Int, to: Int) = run { it.moveMediaItem(from, to) }

    override fun cycleRepeat() = run { c ->
        c.repeatMode = when (c.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
    }

    override fun toggleShuffle() = run { it.shuffleModeEnabled = !it.shuffleModeEnabled }

    // Normalização e volume interno não fazem parte do `Player`: vão direto ao motor, no mesmo processo.
    private fun applyAudio(settings: AudioSettings) {
        val player = PlaybackService.current ?: return
        player.apply(settings.copy(volume = player.settings.volume, visualizer = player.settings.visualizer))
    }

    override fun setAudio(settings: AudioSettings) {
        audio = settings
        applyAudio(settings)
    }

    override fun setSleep(minutes: Int) {
        PlaybackService.current?.setSleep(minutes)
    }

    override fun visualize(onBins: ((IntArray) -> Unit)?) {
        val player = PlaybackService.current ?: return
        player.spectrum = onBins
        player.apply(player.settings.copy(visualizer = onBins != null))
    }

    override fun stop() = run { c ->
        c.stop()
        c.clearMediaItems()
    }
}
