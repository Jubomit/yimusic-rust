package com.yimusic.mobile.ui

import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.Repeat
import com.yimusic.mobile.player.Track

/** Retrato do player para a interface. */
data class PlayerUi(
    val queue: List<Track> = emptyList(),
    val index: Int = 0,
    val playing: Boolean = false,
    val buffering: Boolean = false,
    val positionMs: Long = 0,
    val durationMs: Long = 0,
    val repeat: Repeat = Repeat.OFF,
    val shuffle: Boolean = false,
    val error: String? = null,
    /** Anúncio do YouTube antes da faixa. */
    val ad: Boolean = false,
    /** Para onde `next()` e `previous()` levam agora; -1 = lugar nenhum. */
    val nextIndex: Int = -1,
    val previousIndex: Int = -1,
) {
    val track: Track? get() = queue.getOrNull(index)
    val upNext: Track? get() = queue.getOrNull(nextIndex)
    val before: Track? get() = queue.getOrNull(previousIndex)
}

interface PlayerControls {
    fun play(tracks: List<Track>, start: Int = 0, shuffle: Boolean = false)
    fun playNext(track: Track)
    fun addToQueue(tracks: List<Track>)
    fun toggle()
    fun pause()
    fun next()
    fun previous()
    fun seek(positionMs: Long)
    fun jumpTo(index: Int)
    fun remove(index: Int)
    fun move(from: Int, to: Int)
    fun cycleRepeat()
    fun toggleShuffle()
    fun setAudio(settings: AudioSettings)
    fun stop()
    /** Minutos até pausar; 0 cancela; -1 no fim da faixa. */
    fun setSleep(minutes: Int)
    /** Liga o visualizador; `null` desliga. */
    fun visualize(onBins: ((IntArray) -> Unit)?)
}
