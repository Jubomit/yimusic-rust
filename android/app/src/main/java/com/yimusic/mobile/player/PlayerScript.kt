package com.yimusic.mobile.player

/**
 * Ponte entre o preload.js do desktop e o Android: imita o `__TAURI_INTERNALS__`
 * usando um WebMessageListener restrito à origem do YouTube Music.
 */
internal const val BRIDGE_NAME = "yimusicBridge"
internal const val PLAYER_ORIGIN = "https://music.youtube.com"

private val SHIM = """
(() => {
  if (window.top !== window || location.hostname !== "music.youtube.com") return;
  const bridge = window.$BRIDGE_NAME;
  if (!bridge) return;
  const decoder = new TextDecoder();
  const post = (cmd, body) => bridge.postMessage(JSON.stringify({ cmd, body }));
  window.__TAURI_INTERNALS__ = {
    invoke(cmd, data) {
      if (cmd === "player_ready") {
        return new Promise((resolve) => {
          window.__yimusicReady = resolve;
          post(cmd, "");
        });
      }
      if (cmd === "player_spectrum") {
        let sum = 0;
        for (const v of data) sum += v;
        post(cmd, String(data.length ? Math.round(sum / data.length) : 0));
      } else if (data) {
        post(cmd, decoder.decode(data));
      }
      return Promise.resolve();
    },
  };
  // A WebView fica fora da tela: a página não pode achar que foi para o fundo.
  Object.defineProperty(document, "visibilityState", { get: () => "visible" });
  Object.defineProperty(document, "hidden", { get: () => false });
  document.addEventListener("visibilitychange", (e) => e.stopImmediatePropagation(), true);
  let broken = false;
  setInterval(() => {
    // Tela "Algo deu errado" do player: o <video> não dispara erro, então avisa o app.
    if (!broken && document.querySelector(".ytp-error")?.textContent.trim()) {
      broken = true;
      post("player_broken", "");
    }
    document.querySelector(".ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button")?.click();
    document.querySelector("ytmusic-you-there-renderer button")?.click();
  }, 1000);
})();
"""

internal fun playerScript(preload: String, token: String) =
    SHIM + "\n" + preload.replace("__YIMUSIC_TOKEN__", token)
