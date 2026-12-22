package com.yimusic.mobile.player

import android.annotation.SuppressLint
import android.content.Context
import android.view.View
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebViewCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener
import kotlin.coroutines.resume

/** URLs de stream vistas pela página e os dados para escolher a certa. */
data class Capture(val urls: List<String>, val metaJson: String)

class CaptureException(message: String) : Exception(message)

// Mesmos scripts de observação do desktop (src-tauri/src/downloads.rs).
private const val OBSERVER = """
(() => {
  if (window.top !== window || location.hostname !== "music.youtube.com") return;
  const urls = [];
  Object.defineProperty(window, "__ymdl", { value: urls });
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (urls.length < 300 && String(e.name).includes("googlevideo.com/videoplayback")) urls.push(e.name);
      }
    }).observe({ type: "resource", buffered: true });
  } catch {}
  Object.defineProperty(document, "visibilityState", { get: () => "visible" });
  setInterval(() => document.querySelectorAll("video, audio").forEach((m) => { m.muted = true; }), 100);
})();
"""

private fun pollScript(id: String) = """
(() => {
  try {
    const urls = (window.__ymdl || []).slice();
    document.querySelector(".ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button")?.click();
    const mp = document.querySelector("#movie_player");
    if (!mp || typeof mp.getPlayerResponse !== "function") return { urls };
    const pr = mp.getPlayerResponse();
    const vid = pr?.videoDetails?.videoId || mp.getVideoData?.()?.video_id || "";
    if (vid !== "$id") return { urls };
    const st = pr?.playabilityStatus?.status || "";
    if (st === "ERROR" || st === "UNPLAYABLE" || st === "LOGIN_REQUIRED")
      return { unplayable: String(pr?.playabilityStatus?.reason || "Faixa indisponível para download.") };
    const ad = document.querySelector("#movie_player.ad-showing") !== null;
    const v = document.querySelector("video");
    if (v && v.paused && !ad) v.play().catch(() => {});
    const fmts = (pr?.streamingData?.adaptiveFormats || []).filter((f) => String(f.mimeType).startsWith("audio/"));
    const clens = fmts.map((f) => Number(f.contentLength || 0)).filter((n) => n > 0);
    const ms = fmts.map((f) => Number(f.approxDurationMs || 0)).filter((n) => n > 0);
    const a = pr?.playerConfig?.audioConfig || {};
    const lkfs = [a.trackAbsoluteLoudnessLkfs, a.perceptualLoudnessDb, Number.isFinite(a.loudnessDb) ? a.loudnessDb - 7 : NaN]
      .map(Number).find((n) => Number.isFinite(n));
    return { urls, meta: { clens, lengthSeconds: Number(pr?.videoDetails?.lengthSeconds || 0),
      preciseDuration: ms.length ? Math.min(...ms) / 1000 : 0, lkfs: Number.isFinite(lkfs) ? lkfs : null } };
  } catch { return null; }
})()
"""

/** Lê a resposta do script de coleta; devolve null enquanto não há dados. */
fun parsePoll(result: String?): Capture? {
    val o = runCatching { JSONTokener(result ?: "null").nextValue() as? JSONObject }.getOrNull() ?: return null
    o.optString("unplayable").takeIf { it.isNotEmpty() }?.let { throw CaptureException(it.take(160)) }
    val meta = o.optJSONObject("meta") ?: return null
    val urls = o.optJSONArray("urls") ?: JSONArray()
    return Capture((0 until urls.length()).map(urls::getString), meta.toString())
}

/** Resumo para o diário: só parâmetros do formato, nunca a URL. */
private fun describe(raw: String, seen: Capture?): String {
    val urls = seen?.urls ?: runCatching {
        val a = (JSONTokener(raw).nextValue() as JSONObject).getJSONArray("urls")
        (0 until a.length()).map(a::getString)
    }.getOrDefault(emptyList())
    val formats = urls.map { url ->
        val uri = android.net.Uri.parse(url)
        listOf("itag", "clen", "mime", "sabr").joinToString("/") { key ->
            if (uri.isHierarchical) uri.getQueryParameter(key).orEmpty() else ""
        }
    }.distinct().take(5)
    val clens = seen?.let { JSONObject(it.metaJson).optJSONArray("clens") }
    return "urls=${urls.size} formatos=$formats meta=${seen != null} clens=$clens"
}

/** WebView muda, só para descobrir a URL do áudio de uma faixa a baixar. */
class CaptureEngine(private val context: Context) {
    val userAgent: String by lazy { desktopUserAgent(android.webkit.WebSettings.getDefaultUserAgent(context)) }

    /**
     * Abre a faixa e chama `pick` a cada coleta até ela devolver um stream.
     * Uma página nova por faixa: assim as URLs não se misturam.
     */
    @SuppressLint("SetJavaScriptEnabled", "RequiresFeature")
    suspend fun <T : Any> capture(videoId: String, pick: (Capture) -> T?): T = withContext(Dispatchers.Main) {
        require(isVideoId(videoId))
        val view = WebView(context.applicationContext)
        try {
            view.settings.apply {
                javaScriptEnabled = true
                domStorageEnabled = true
                mediaPlaybackRequiresUserGesture = false
                allowFileAccess = false
                allowContentAccess = false
                userAgentString = userAgent
            }
            view.webViewClient = WebViewClient()
            WebViewCompat.addDocumentStartJavaScript(view, OBSERVER, setOf(PLAYER_ORIGIN))
            view.measure(
                View.MeasureSpec.makeMeasureSpec(1280, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(720, View.MeasureSpec.EXACTLY),
            )
            view.layout(0, 0, 1280, 720)
            view.loadUrl("$PLAYER_ORIGIN/watch?v=$videoId")
            val log = DebugLog(context)
            var polls = 0
            withTimeoutOrNull(45_000) {
                var found: T? = null
                while (found == null) {
                    delay(300)
                    val raw = suspendCancellableCoroutine { c -> view.evaluateJavascript(pollScript(videoId)) { c.resume(it) } }
                    val seen = parsePoll(raw)
                    if (polls++ % 30 == 0) log.add("coleta ${describe(raw, seen)}")
                    found = seen?.let(pick)
                }
                found
            } ?: throw CaptureException("Tempo esgotado ao obter o áudio no YouTube Music.")
        } finally {
            view.destroy()
        }
    }
}
