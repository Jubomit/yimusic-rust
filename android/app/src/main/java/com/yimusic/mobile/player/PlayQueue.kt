package com.yimusic.mobile.player

private val VIDEO_ID = Regex("^[A-Za-z0-9_-]{6,20}$")

fun isVideoId(id: String) = VIDEO_ID.matches(id)

data class Track(
    val id: String,
    val title: String = "",
    val artist: String = "",
    val artworkUrl: String? = null,
    val durationMs: Long = 0,
    val album: String = "",
    val artistId: String = "",
) {
    companion object
}

/** Entrada da fila: `key` distingue a mesma faixa repetida. */
data class Entry(val key: Long, val track: Track)

enum class Repeat { OFF, ONE, ALL }

/** Fila de reprodução. Só ids válidos entram (o id vai para a URL do player). */
class PlayQueue {
    private var nextKey = 0L
    private val list = mutableListOf<Entry>()

    val entries: List<Entry> get() = list

    /** Muda sempre que o conteúdo ou a ordem da fila muda. */
    var version = 0
        private set
    var index = 0
        private set
    val current: Entry? get() = list.getOrNull(index)

    /** Ordem original enquanto o aleatório está ligado. */
    private var ordered: MutableList<Long>? = null
    val shuffled: Boolean get() = ordered != null

    /** Liga: embaralha o que vem depois da atual. Desliga: volta à ordem original. */
    fun setShuffle(on: Boolean, random: kotlin.random.Random = kotlin.random.Random.Default) {
        if (on == shuffled) return
        version++
        val playing = current?.key
        if (on) {
            ordered = list.mapTo(mutableListOf()) { it.key }
            if (index + 1 < list.size) list.subList(index + 1, list.size).shuffle(random)
        } else {
            val position = ordered.orEmpty().withIndex().associate { it.value to it.index }
            list.sortBy { position[it.key] ?: Int.MAX_VALUE }
            ordered = null
            index = list.indexOfFirst { it.key == playing }.coerceAtLeast(0)
        }
    }

    /** Com o aleatório ligado, a escolhida vai para o começo e todas as outras são embaralhadas. */
    fun set(tracks: List<Track>, start: Int, random: kotlin.random.Random = kotlin.random.Random.Default) {
        version++
        val shuffle = shuffled
        ordered = null
        list.clear()
        list.addAll(wrap(tracks))
        index = start.coerceIn(0, maxOf(0, list.size - 1))
        if (shuffle && list.isNotEmpty()) {
            ordered = list.mapTo(mutableListOf()) { it.key }
            list.add(0, list.removeAt(index))
            list.subList(1, list.size).shuffle(random)
            index = 0
        }
    }

    fun add(at: Int, tracks: List<Track>) {
        version++
        val where = at.coerceIn(0, list.size)
        val added = wrap(tracks)
        if (list.isNotEmpty() && where <= index) index += added.size
        list.addAll(where, added)
        ordered?.addAll(added.map { it.key })
    }

    /** Remove `[from, to)`. Devolve true se a faixa atual saiu. */
    fun remove(from: Int, to: Int): Boolean {
        version++
        val a = from.coerceIn(0, list.size)
        val b = to.coerceIn(a, list.size)
        val lostCurrent = index in a until b
        list.subList(a, b).clear()
        index = when {
            lostCurrent -> a
            index >= b -> index - (b - a)
            else -> index
        }.coerceIn(0, maxOf(0, list.size - 1))
        return lostCurrent
    }

    /** Move `[from, to)` para que o bloco comece em `newFrom`. */
    fun move(from: Int, to: Int, newFrom: Int) {
        version++
        val a = from.coerceIn(0, list.size)
        val b = to.coerceIn(a, list.size)
        val playing = current?.key
        val block = list.subList(a, b).toList()
        list.subList(a, b).clear()
        list.addAll(newFrom.coerceIn(0, list.size), block)
        index = list.indexOfFirst { it.key == playing }.coerceAtLeast(0)
    }

    fun jumpTo(i: Int) {
        if (i in list.indices) index = i
    }

    /** Próxima posição quando a faixa termina sozinha; null = fim da fila. */
    fun indexAfterEnd(repeat: Repeat): Int? = when {
        list.isEmpty() -> null
        repeat == Repeat.ONE -> index
        index + 1 < list.size -> index + 1
        repeat == Repeat.ALL -> 0
        else -> null
    }

    private fun wrap(tracks: List<Track>) =
        tracks.filter { isVideoId(it.id) }.map { Entry(nextKey++, it) }
}
