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
  // O app calcula a posição sozinho: se só ela andou, um aviso por segundo basta.
  let lastKey = "", lastAt = 0, lastTime = 0;
  const repeated = (body) => {
    const { currentTime, ...rest } = JSON.parse(body);
    const key = JSON.stringify(rest), now = performance.now();
    if (key === lastKey && now - lastAt < 900 && Math.abs(currentTime - lastTime) < 2) return true;
    lastKey = key; lastAt = now; lastTime = currentTime;
    return false;
  };
  // Página reserva (próxima faixa): carrega, mas nenhum play acontece até ela ser a da vez.
  // Dois players tocando disputariam o foco de áudio, e a música atual pararia.
  let held = true;
  const waiting = [];
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    if (!held) return play.call(this);
    return new Promise((resolve, reject) => waiting.push(() => play.call(this).then(resolve, reject)));
  };
  const release = () => {
    held = false;
    waiting.splice(0).forEach((run) => run());
  };
  window.__yimusicRelease = release;
  window.__TAURI_INTERNALS__ = {
    invoke(cmd, data) {
      if (cmd === "player_ready") {
        return new Promise((resolve) => {
          window.__yimusicReady = (initial) => {
            resolve(initial);
            // Depois do preload.js guardar os ajustes.
            if (!initial.preloaded) setTimeout(release, 0);
          };
          post(cmd, "");
        });
      }
      if (data) {
        const body = decoder.decode(data);
        if (cmd !== "player_state" || !repeated(body)) post(cmd, body);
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
