package com.yimusic.mobile

import android.content.ComponentName
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.MoreExecutors
import com.yimusic.mobile.player.PlaybackService
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.player.toMediaItem

class MainActivity : ComponentActivity() {
    private var future: ListenableFuture<MediaController>? = null
    private var controller by mutableStateOf<MediaController?>(null)
    private var title by mutableStateOf("")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            App(
                title = title,
                onPrevious = { controller?.seekToPrevious() },
                onToggle = { controller?.let { if (it.playWhenReady) it.pause() else it.play() } },
                onNext = { controller?.seekToNext() },
            )
        }
    }

    override fun onStart() {
        super.onStart()
        val token = SessionToken(this, ComponentName(this, PlaybackService::class.java))
        future = MediaController.Builder(this, token).buildAsync().also { f ->
            f.addListener({
                val c = f.get()
                c.addListener(object : Player.Listener {
                    override fun onEvents(player: Player, events: Player.Events) {
                        title = player.mediaMetadata.title?.toString().orEmpty()
                    }
                })
                title = c.mediaMetadata.title?.toString().orEmpty()
                controller = c
                handle(intent)
            }, MoreExecutors.directExecutor())
        }
    }

    override fun onStop() {
        future?.let(MediaController::releaseFuture)
        future = null
        controller = null
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handle(intent)
    }

    /** Só em build de debug: `--es ids a,b,c` monta a fila de teste pelo adb. */
    private fun handle(intent: Intent) {
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return
        tune(intent)
        // `--ei left 10`: pula para 10 s antes do fim, para testar a troca de faixa.
        val left = intent.getIntExtra("left", 0)
        if (left > 0) controller?.let { if (it.duration > 0) it.seekTo(it.duration - left * 1000L) }
        intent.removeExtra("left")
        val ids = intent.getStringExtra("ids") ?: return
        intent.removeExtra("ids")
        val c = controller ?: return
        c.setMediaItems(ids.split(',').mapIndexed { i, id -> Track(id, "Teste ${i + 1}", "YiMusic").toMediaItem() })
        c.repeatMode = Player.REPEAT_MODE_ALL
        c.prepare()
        c.play()
    }

    /** Ajustes de teste: `--es volume 0.02 --es preamp -12 --ez spectrum true`. */
    private fun tune(intent: Intent) {
        val engine = PlaybackService.current?.engine ?: return
        var next = engine.settings
        intent.getStringExtra("volume")?.toFloatOrNull()?.let { next = next.copy(volume = it.coerceIn(0f, 1f)) }
        intent.getStringExtra("preamp")?.toFloatOrNull()?.let { next = next.copy(preamp = it.coerceIn(-12f, 12f)) }
        if (intent.hasExtra("spectrum")) next = next.copy(visualizer = intent.getBooleanExtra("spectrum", false))
        if (next != engine.settings) engine.apply(next)
        listOf("volume", "preamp", "spectrum").forEach(intent::removeExtra)
    }
}

@Composable
fun App(title: String = "", onPrevious: () -> Unit = {}, onToggle: () -> Unit = {}, onNext: () -> Unit = {}) {
    MaterialTheme(colorScheme = darkColorScheme()) {
        Surface(Modifier.fillMaxSize()) {
            Column(verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                Text("YiMusic", style = MaterialTheme.typography.headlineLarge)
                Text(title)
                Row {
                    Button(onClick = onPrevious) { Text("Anterior") }
                    Button(onClick = onToggle) { Text("Tocar/Pausar") }
                    Button(onClick = onNext) { Text("Próxima") }
                }
            }
        }
    }
}
