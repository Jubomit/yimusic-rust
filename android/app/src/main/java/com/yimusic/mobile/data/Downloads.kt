package com.yimusic.mobile.data

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yimusic.mobile.core.CoreProvider
import com.yimusic.mobile.player.CaptureEngine
import com.yimusic.mobile.player.OfflineAudio
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.player.toJson
import com.yimusic.mobile.ui.userMessage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import uniffi.yimusic_android.Progress
import uniffi.yimusic_android.pickStream

data class Downloaded(val track: Track, val bytes: Long)

enum class JobStatus { QUEUED, CAPTURING, DOWNLOADING, ERROR }

data class Job(val track: Track, val status: JobStatus, val progress: Float = 0f, val error: String = "")

fun parseDownloads(json: String): Pair<List<Downloaded>, Long> {
    val o = JSONObject(json)
    val array = o.optJSONArray("tracks")
    val tracks = (0 until (array?.length() ?: 0)).map { i ->
        val t = array!!.getJSONObject(i)
        val cover = t.optString("cover")
        Downloaded(
            Track(
                id = t.optString("id"),
                title = t.optString("title"),
                artist = t.optString("artist"),
                artworkUrl = cover.takeIf { it.startsWith("file://") || it.startsWith("https://") },
                durationMs = t.optLong("duration") * 1000,
                album = t.optString("album"),
                artistId = t.optJSONArray("artists")?.optJSONObject(0)?.optString("id").orEmpty(),
            ),
            t.optLong("bytes"),
        )
    }
    return tracks to o.optLong("totalBytes")
}

class Downloads private constructor(private val context: Context, private val scope: CoroutineScope) {
    private val core by lazy { CoreProvider.get(context) }
    private val capture = CaptureEngine(context)

    var library by mutableStateOf(listOf<Downloaded>())
        private set
    var totalBytes by mutableStateOf(0L)
        private set
    var jobs by mutableStateOf(listOf<Job>())
        private set
    private var running = false
    private var current: Pair<String, kotlinx.coroutines.Job>? = null

    init {
        refresh()
    }

    fun has(id: String) = library.any { it.track.id == id }

    fun file(id: String): OfflineAudio? = core.downloadFile(id)?.let { OfflineAudio(it.path, it.lkfs) }

    fun refresh() {
        val (tracks, bytes) = parseDownloads(core.downloadsList())
        library = tracks
        totalBytes = bytes
    }

    fun add(tracks: List<Track>) {
        val known = library.map { it.track.id }.toSet() + jobs.filter { it.status != JobStatus.ERROR }.map { it.track.id }
        val fresh = tracks.distinctBy { it.id }.filter { it.id !in known }.take(200)
        if (fresh.isEmpty()) return
        jobs = jobs.filterNot { j -> fresh.any { it.id == j.track.id } } + fresh.map { Job(it, JobStatus.QUEUED) }
        pump()
    }

    fun cancel(id: String) {
        val status = jobs.firstOrNull { it.track.id == id }?.status
        jobs = jobs.filterNot { it.track.id == id }
        if (status == JobStatus.DOWNLOADING) core.downloadCancel()
        if (status == JobStatus.DOWNLOADING || status == JobStatus.CAPTURING) {
            current?.takeIf { it.first == id }?.second?.cancel()
        }
    }

    fun remove(id: String) {
        core.downloadRemove(id)
        refresh()
    }

    private fun update(id: String, change: (Job) -> Job) {
        jobs = jobs.map { if (it.track.id == id) change(it) else it }
    }

    private fun pump() {
        if (running) return
        running = true
        scope.launch {
            try {
                while (true) {
                    val job = jobs.firstOrNull { it.status == JobStatus.QUEUED } ?: break
                    val task = scope.launch { run(job.track) }
                    current = job.track.id to task
                    task.join()
                    current = null
                }
            } finally {
                running = false
            }
        }
    }

    private suspend fun run(track: Track) {
        val id = track.id
        var downloading = false
        try {
            update(id) { it.copy(status = JobStatus.CAPTURING) }
            val pick = capture.capture(id) { pickStream(it.urls, it.metaJson) }
            if (jobs.none { it.track.id == id }) return
            update(id) { it.copy(status = JobStatus.DOWNLOADING) }
            val json = track.toJson()
                .put("cover", track.artworkUrl.orEmpty())
                .put("duration", track.durationMs / 1000.0)
                .toString()
            val progress = object : Progress {
                private var shown = -1

                override fun update(received: ULong, total: ULong) {
                    if (total == 0uL) return
                    val percent = (received.toDouble() / total.toDouble() * 100).toInt().coerceAtMost(99)
                    if (percent == shown) return
                    shown = percent
                    scope.launch { update(id) { it.copy(progress = percent / 100f) } }
                }
            }
            downloading = true
            withContext(Dispatchers.IO) { core.download(json, pick, capture.userAgent, progress) }
            jobs = jobs.filterNot { it.track.id == id }
            refresh()
        } catch (e: CancellationException) {
            if (downloading) remove(id)
            throw e
        } catch (e: Exception) {
            val message = (e as? com.yimusic.mobile.player.CaptureException)?.message ?: e.userMessage()
            update(id) { it.copy(status = JobStatus.ERROR, error = message) }
        }
    }

    companion object {
        @Volatile
        private var instance: Downloads? = null

        fun get(context: Context): Downloads = instance ?: synchronized(this) {
            instance ?: Downloads(context.applicationContext, MainScope()).also { instance = it }
        }
    }
}
