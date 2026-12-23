package com.yimusic.mobile

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import com.yimusic.mobile.data.Downloads
import com.yimusic.mobile.player.PlaybackService
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.ui.App
import com.yimusic.mobile.ui.AppSlots
import com.yimusic.mobile.ui.DownloadAction
import com.yimusic.mobile.ui.DownloadsScreen

class MainActivity : ComponentActivity() {
    private val viewModel: AppViewModel by viewModels()
    private val login = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (result.resultCode == RESULT_OK) viewModel.model.onSignedIn()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val version = packageManager.getPackageInfo(packageName, 0).versionName.orEmpty()
        val downloads = Downloads.get(this)
        setContent {
            App(
                viewModel.model,
                AppSlots(
                    onSignIn = { login.launch(Intent(this, LoginActivity::class.java)) },
                    version = version,
                    downloads = { DownloadsScreen(viewModel.model, downloads) },
                    trackActions = { close, track -> DownloadAction(downloads, track, close) },
                    downloadAll = downloads::add,
                ),
            )
        }
        handle(intent)
    }

    override fun onStart() {
        super.onStart()
        viewModel.visible = true
    }

    override fun onStop() {
        viewModel.visible = false
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handle(intent)
    }

    /**
     * Só em build de debug, para os testes pelo adb: `--es ids a,b,c` monta a fila;
     * `--es volume 0.02 --ez spectrum true` ajustam o áudio;
     * `--ei left 10` pula para 10 s antes do fim.
     */
    private fun handle(intent: Intent) {
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return
        val player = viewModel.player
        intent.getStringExtra("ids")?.let { ids ->
            player.play(ids.split(',').mapIndexed { i, id -> Track(id, "Teste ${i + 1}", "YiMusic") })
            player.cycleRepeat()
        }
        PlaybackService.current?.let { service ->
            var next = service.settings
            intent.getStringExtra("volume")?.toFloatOrNull()?.let { next = next.copy(volume = it.coerceIn(0f, 1f)) }
            if (intent.hasExtra("spectrum")) next = next.copy(visualizer = intent.getBooleanExtra("spectrum", false))
            if (next != service.settings) service.apply(next)
        }
        val left = intent.getIntExtra("left", 0)
        if (left > 0 && viewModel.model.playerUi.durationMs > 0) player.seek(viewModel.model.playerUi.durationMs - left * 1000L)
        listOf("ids", "volume", "spectrum", "left").forEach(intent::removeExtra)
    }
}
