package com.yimusic.mobile

import android.app.Application
import android.webkit.CookieManager
import android.webkit.WebStorage
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.yimusic.mobile.core.CoreProvider
import com.yimusic.mobile.data.CoreSource
import com.yimusic.mobile.data.KeyValue
import com.yimusic.mobile.data.LocalData
import com.yimusic.mobile.data.MusicSource
import com.yimusic.mobile.ui.AppModel
import com.yimusic.mobile.ui.ServicePlayer
import java.io.File
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

class AppViewModel(application: Application) : AndroidViewModel(application) {
    private val core by lazy { CoreProvider.get(application) }
    private val store = object : KeyValue {
        override fun get(key: String) = core.storeGet(key)
        override fun set(key: String, value: String) {
            runCatching { core.storeSet(key, value) }
        }
    }
    private lateinit var listener: AppModel
    val player = ServicePlayer(application) { listener.onPlayer(it) }
    private val catalog = CoreSource(File(application.filesDir, "home.json")) { core }
    private val source = object : MusicSource by catalog {
        override fun logout() {
            catalog.logout()
            CookieManager.getInstance().removeAllCookies(null)
            WebStorage.getInstance().deleteAllData()
        }
    }
    val model = AppModel(source, player, LocalData(store), viewModelScope).also { listener = it }

    init {
        model.start()
        player.setAudio(model.audio)
        refreshVault()
        viewModelScope.launch {
            while (isActive) {
                delay(500)
                if (visible && (model.playerUi.playing || model.playerUi.buffering)) player.publish()
            }
        }
    }

    /** Fora da tela, a posição não precisa andar; ao voltar, é lida na hora. */
    var visible = false
        set(value) {
            field = value
            if (value) player.publish()
        }

    /**
     * O Google troca cookies da sessão com o uso. Os novos ficam no pote das WebViews;
     * aqui eles voltam para o cofre. Se a conferência falhar, o cofre antigo é mantido.
     */
    private fun refreshVault() {
        if (!model.signedIn) return
        val cookie = CookieManager.getInstance().getCookie("https://music.youtube.com").orEmpty()
        if ("SAPISID=" !in cookie) return
        viewModelScope.launch {
            runCatching { source.importCookie(cookie) }
        }
    }

    override fun onCleared() {
        player.release()
    }
}
