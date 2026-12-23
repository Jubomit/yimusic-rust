package com.yimusic.mobile.player

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PowerManager
import android.os.Process
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.session.CacheBitmapLoader
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.yimusic.mobile.MainActivity
import com.yimusic.mobile.R
import com.yimusic.mobile.data.Downloads
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel

/**
 * O serviço é exportado porque o sistema precisa dele (notificação, fone, tela de bloqueio).
 * Só entram o próprio app e quem o Android autoriza a controlar mídia; outro app instalado, não.
 */
internal fun mayControl(ownUid: Boolean, trusted: Boolean, legacyUnknown: Boolean, sdk: Int): Boolean =
    ownUid || trusted || (legacyUnknown && sdk < Build.VERSION_CODES.P)

/** Antes do Android 9 o sistema não diz quem mandou o comando: recusar aí mataria o botão do fone. */
private fun accepts(controller: MediaSession.ControllerInfo) = mayControl(
    ownUid = controller.uid == Process.myUid(),
    trusted = controller.isTrusted,
    legacyUnknown = controller.controllerVersion == MediaSession.ControllerInfo.LEGACY_CONTROLLER_VERSION &&
        controller.packageName == MediaSession.ControllerInfo.LEGACY_CONTROLLER_PACKAGE_NAME,
    sdk = Build.VERSION.SDK_INT,
)

class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null
    private val scope = MainScope()
    private lateinit var player: WebPlayer
    private lateinit var wake: PowerManager.WakeLock
    private lateinit var wifi: WifiManager.WifiLock

    /** Fone desconectado: pausa em vez de tocar no alto-falante. */
    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            DebugLog(context).add("fone desconectado")
            player.pause()
        }
    }

    override fun onCreate() {
        super.onCreate()
        val downloads = Downloads.get(this)
        player = WebPlayer(this, downloads::file)
        current = player
        wake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "yimusic:playback")
            .apply { setReferenceCounted(false) }
        @Suppress("DEPRECATION")
        wifi = applicationContext.getSystemService(WifiManager::class.java)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "yimusic:playback")
            .apply { setReferenceCounted(false) }
        val store = QueueStore(filesDir)
        store.load()?.let(player::restore)
        player.addListener(object : Player.Listener {
            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) = holdLocks(playWhenReady)

            override fun onEvents(player: Player, events: Player.Events) {
                // A faixa nova pode ser baixada (sem Wi-Fi) ou da internet.
                if (events.contains(Player.EVENT_MEDIA_ITEM_TRANSITION)) holdLocks(player.playWhenReady)
                if (events.containsAny(
                        Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_TIMELINE_CHANGED,
                        Player.EVENT_PLAY_WHEN_READY_CHANGED, Player.EVENT_REPEAT_MODE_CHANGED,
                        Player.EVENT_POSITION_DISCONTINUITY,
                    )
                ) {
                    store.save(this@PlaybackService.player.snapshot())
                }
            }
        })
        ContextCompat.registerReceiver(
            this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        setMediaNotificationProvider(
            DefaultMediaNotificationProvider(this).apply { setSmallIcon(R.drawable.ic_notification) },
        )
        session = MediaSession.Builder(this, player)
            .setSessionActivity(open)
            .setBitmapLoader(CacheBitmapLoader(CoverLoader(this, scope)))
            .setCallback(object : MediaSession.Callback {
                override fun onConnect(
                    session: MediaSession,
                    controller: MediaSession.ControllerInfo,
                ): MediaSession.ConnectionResult {
                    if (accepts(controller)) return super.onConnect(session, controller)
                    DebugLog(this@PlaybackService).add("controle recusado: ${controller.packageName}")
                    return MediaSession.ConnectionResult.reject()
                }

                @Deprecated("Só para o diário: diz quem mandou cada comando")
                override fun onPlayerCommandRequest(
                    mediaSession: MediaSession,
                    controller: MediaSession.ControllerInfo,
                    playerCommand: Int,
                ): Int {
                    DebugLog(this@PlaybackService).add("comando $playerCommand de ${controller.packageName}")
                    return SessionResult.RESULT_SUCCESS
                }

                override fun onAddMediaItems(
                    mediaSession: MediaSession,
                    controller: MediaSession.ControllerInfo,
                    mediaItems: List<MediaItem>,
                ): ListenableFuture<List<MediaItem>> = Futures.immediateFuture(mediaItems)
            })
            .build()
    }

    @Suppress("WakelockTimeout")
    private fun holdLocks(hold: Boolean) {
        if (hold) wake.acquire() else if (wake.isHeld) wake.release()
        if (hold && player.streaming) wifi.acquire() else if (wifi.isHeld) wifi.release()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (!player.playWhenReady) stopSelf()
    }

    override fun onLowMemory() {
        super.onLowMemory()
        player.dropPreload()
    }

    override fun onDestroy() {
        QueueStore(filesDir).save(player.snapshot())
        unregisterReceiver(noisy)
        holdLocks(false)
        session?.release()
        player.release()
        scope.cancel()
        current = null
        session = null
        super.onDestroy()
    }

    companion object {
        /** Acesso no mesmo processo para ajustes que o `Player` não cobre (normalização, volume interno). */
        var current: WebPlayer? = null
            private set
    }
}
