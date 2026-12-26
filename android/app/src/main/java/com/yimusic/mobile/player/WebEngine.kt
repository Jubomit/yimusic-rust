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
    }

    override var settings = AudioSettings()
    private var autoplay = true
    private val debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    private val token = ByteArray(16).also { SecureRandom().nextBytes(it) }
        .joinToString("") { "%02x".format(it) }
    private val script = playerScript(
        context.assets.open("preload-android.js").bufferedReader().use { it.readText() },
        token,
    )
    private var web: WebView? = null

    private class Spare(val view: WebView, val videoId: String, var ready: Boolean = false)
    private var spare: Spare? = null

    fun load(videoId: String, play: Boolean): Boolean {
        if (!isVideoId(videoId)) return true
        autoplay = play
        if (promote(videoId)) return true
        dropPreload()
        val view = web ?: create()?.also { web = it } ?: return false
        view.loadUrl("$PLAYER_ORIGIN/watch?v=$videoId")
        return true
    }

    fun preload(videoId: String) {
        if (!isVideoId(videoId) || spare?.videoId == videoId) return
        dropPreload()
        val view = create() ?: return
        spare = Spare(view, videoId)
        view.loadUrl("$PLAYER_ORIGIN/watch?v=$videoId")
    }

    fun dropPreload() {
        spare?.view?.destroy()
        spare = null
    }

    private fun promote(videoId: String): Boolean {
        val next = spare?.takeIf { it.videoId == videoId } ?: return false
        spare = null
        web?.destroy()
        web = next.view
        if (next.ready) {
            next.view.evaluateJavascript("window.__yimusicRelease?.()", null)
            command("activate", settings.toJson(autoplay))
        }
        return true
    }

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
        command("volume", next.volume.toDouble())
        command("normalize", next.normalize)
        command("rate", next.rate.toDouble())
        command("compressor", next.compressor)
    }

    override fun stop() {
        dropPreload()
        web?.loadUrl("about:blank")
    }

    override fun release() {
        dropPreload()
        web?.destroy()
        web = null
    }

    private fun command(type: String, value: Any?) {
        val cmd = JSONObject().put("type", type).put("value", value ?: JSONObject.NULL)
        web?.evaluateJavascript("window.__yimusic_$token?.($cmd)", null)
    }

    @SuppressLint("SetJavaScriptEnabled", "RequiresFeature")
    private fun create(): WebView? {
        val view = openWebView(context, WebViewFeature.WEB_MESSAGE_LISTENER, WebViewFeature.DOCUMENT_START_SCRIPT) ?: return null
        if (debuggable) WebView.setWebContentsDebuggingEnabled(true)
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
                if (spare?.view === v) spare = null
                if (web === v) {
                    web = null
                    listener.onEngineLost()
                }
                return true
            }
        }
        val origins = setOf(PLAYER_ORIGIN)
        WebViewCompat.addWebMessageListener(view, BRIDGE_NAME, origins) { v: WebView, message: WebMessageCompat, _: Uri, isMainFrame: Boolean, _: JavaScriptReplyProxy ->
            if (isMainFrame) message.data?.let { if (v === web) receive(v, it) else if (v === spare?.view) receiveSpare(v, it) }
        }
        WebViewCompat.addDocumentStartJavaScript(view, script, origins)
        view.measure(
            View.MeasureSpec.makeMeasureSpec(1280, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(720, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, 1280, 720)
        return view
    }

    private fun parse(raw: String): JSONObject? = if (raw.length > 8192) null else runCatching { JSONObject(raw) }.getOrNull()

    private fun receiveSpare(view: WebView, raw: String) {
        when (parse(raw)?.optString("cmd")) {
            "player_ready" -> {
                spare?.ready = true
                val initial = settings.toJson(autoplay = false).put("preloaded", true).put("held", true)
                view.evaluateJavascript("window.__yimusicReady?.($initial)", null)
            }
            "player_broken" -> view.post { if (spare?.view === view) dropPreload() }
        }
    }

    private fun receive(view: WebView, raw: String) {
        val message = parse(raw) ?: return
        val body = message.optString("body")
        when (message.optString("cmd")) {
            "player_ready" -> view.evaluateJavascript("window.__yimusicReady?.(${settings.toJson(autoplay)})", null)
            "player_state" -> EngineState.parse(body)?.let(listener::onState)
            "player_broken" -> listener.onBroken()
            "player_media_action" -> listener.onMediaAction(body.trim('"'))
        }
    }

    @SuppressLint("RequiresFeature")
    private fun desktopClientHints(view: WebView) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) return
        val metadata = UserAgentMetadata.Builder().setPlatform("Windows").setMobile(false).build()
        WebSettingsCompat.setUserAgentMetadata(view.settings, metadata)
    }
}

internal fun desktopUserAgent(current: String): String {
    val chrome = Regex("Chrome/(\\d+)").find(current)?.groupValues?.get(1) ?: "140"
    return "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) " +
        "Chrome/$chrome.0.0.0 Safari/537.36"
}

internal const val WEBVIEW_OUTDATED = "Atualize o Android System WebView para tocar e baixar músicas."

internal fun openWebView(context: Context, vararg features: String): WebView? = try {
    if (features.all(WebViewFeature::isFeatureSupported)) WebView(context.applicationContext) else null
} catch (_: RuntimeException) {
    null
}
