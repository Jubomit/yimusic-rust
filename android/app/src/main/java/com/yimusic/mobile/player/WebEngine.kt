package com.yimusic.mobile.player

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.net.Uri
import android.view.View
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.security.SecureRandom

private val ALLOWED_HOSTS = setOf("music.youtube.com", "accounts.youtube.com", "consent.youtube.com", "accounts.google.com")

/** WebView fora da tela que toca no player oficial do YouTube Music. Só na thread principal. */
/** O que o [WebPlayer] precisa de um motor de áudio. */
interface Engine {
    var settings: AudioSettings
    fun play()
    fun pause()
    fun seek(ms: Long)
    fun apply(next: AudioSettings)
    fun stop()
    fun release()
}

class WebEngine(private val context: Context, private val listener: Listener) : Engine {
    interface Listener {
        fun onState(state: EngineState)
        fun onMediaAction(action: String)
        fun onEngineLost()
        fun onBroken()
        fun onSpectrum(bins: IntArray) {}
    }

    override var settings = AudioSettings()
    private var autoplay = true
    private val debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    private val token = ByteArray(16).also { SecureRandom().nextBytes(it) }
        .joinToString("") { "%02x".format(it) }
    private val script = playerScript(
        context.assets.open("preload.js").bufferedReader().use { it.readText() },
        token,
    )
    private var web: WebView? = null
    private var spectrumCount = 0
    private val log = DebugLog(context)

    fun load(videoId: String, play: Boolean) {
        if (!isVideoId(videoId)) return
        autoplay = play
        val view = web ?: create().also { web = it }
        view.loadUrl("$PLAYER_ORIGIN/watch?v=$videoId")
    }

    // `autoplay` também vale para uma página que ainda está carregando.
    override fun play() {
        autoplay = true
        command("play", null)
    }

    override fun pause() {
        autoplay = false
        command("pause", null)
    }
    override fun seek(ms: Long) = command("seek", ms / 1000.0)

    override fun apply(next: AudioSettings) {
        settings = next
        command("eq", org.json.JSONArray(next.eq.map { it.toDouble() }))
        command("preamp", next.preamp.toDouble())
        command("volume", next.volume.toDouble())
        command("normalize", next.normalize)
        command("rate", next.rate.toDouble())
        command("compressor", next.compressor)
        command("visualizer", next.visualizer)
    }

    override fun stop() {
        web?.loadUrl("about:blank")
    }

    override fun release() {
        web?.destroy()
        web = null
    }

    private fun command(type: String, value: Any?) {
        val cmd = JSONObject().put("type", type).put("value", value ?: JSONObject.NULL)
        web?.evaluateJavascript("window.__yimusic_$token?.($cmd)", null)
    }

    @SuppressLint("SetJavaScriptEnabled", "RequiresFeature")
    private fun create(): WebView {
        check(
            WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) &&
                WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT),
        ) { "Atualize o Android System WebView" }
        if (debuggable) WebView.setWebContentsDebuggingEnabled(true)
        val view = WebView(context.applicationContext)
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            useWideViewPort = true
            loadWithOverviewMode = true
            allowFileAccess = false
            allowContentAccess = false
            userAgentString = desktopUserAgent(userAgentString)
        }
        desktopClientHints(view)
        view.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false)
        view.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(v: WebView, request: WebResourceRequest): Boolean {
                val url: Uri = request.url
                return !(url.scheme == "https" && url.host in ALLOWED_HOSTS)
            }

            override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                v.destroy()
                if (web === v) web = null
                listener.onEngineLost()
                return true
            }
        }
        val origins = setOf(PLAYER_ORIGIN)
        WebViewCompat.addWebMessageListener(view, BRIDGE_NAME, origins) { v: WebView, message: WebMessageCompat, _: Uri, isMainFrame: Boolean, _: JavaScriptReplyProxy ->
            if (isMainFrame && v === web) message.data?.let { receive(v, it) }
        }
        WebViewCompat.addDocumentStartJavaScript(view, script, origins)
        // Sem janela, a página precisa de um tamanho para montar o player.
        view.measure(
            View.MeasureSpec.makeMeasureSpec(1280, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(720, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, 1280, 720)
        return view
    }

    private fun receive(view: WebView, raw: String) {
        if (raw.length > 8192) return
        val message = try {
            JSONObject(raw)
        } catch (_: org.json.JSONException) {
            return
        }
        val body = message.optString("body")
        when (message.optString("cmd")) {
            "player_ready" -> view.evaluateJavascript("window.__yimusicReady?.(${settings.toJson(autoplay)})", null)
            "player_state" -> EngineState.parse(body)?.let(listener::onState)
            "player_broken" -> listener.onBroken()
            "player_media_action" -> listener.onMediaAction(body.trim('"'))
            // Só a média do espectro, para conferir o EQ no log de debug.
            "player_spectrum" -> {
                val bins = body.split(',').mapNotNull { it.toIntOrNull()?.coerceIn(0, 255) }.take(64).toIntArray()
                listener.onSpectrum(bins)
                if (debuggable && spectrumCount++ % 60 == 0) log.add("spectrum=${bins.average().toInt()}")
            }
        }
    }

    @SuppressLint("RequiresFeature")
    private fun desktopClientHints(view: WebView) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) return
        val metadata = UserAgentMetadata.Builder().setPlatform("Windows").setMobile(false).build()
        WebSettingsCompat.setUserAgentMetadata(view.settings, metadata)
    }
}

/** A mesma versão do player do desktop: o YouTube Music entrega outra página para celular. */
internal fun desktopUserAgent(current: String): String {
    val chrome = Regex("Chrome/(\\d+)").find(current)?.groupValues?.get(1) ?: "140"
    return "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) " +
        "Chrome/$chrome.0.0.0 Safari/537.36"
}
