package com.yimusic.mobile.player

internal const val BRIDGE_NAME = "yimusicBridge"
internal const val PLAYER_ORIGIN = "https://music.youtube.com"

private val SHIM = """
(() => {
  if (window.top !== window || location.hostname !== "music.youtube.com") return;
  const bridge = window.$BRIDGE_NAME;
  if (!bridge) return;
  const decoder = new TextDecoder();
  const post = (cmd, body) => bridge.postMessage(JSON.stringify({ cmd, body }));
  let lastKey = "", lastAt = 0, lastTime = 0;
  const repeated = (body) => {
    const { currentTime, ...rest } = JSON.parse(body);
    const key = JSON.stringify(rest), now = performance.now();
    if (key === lastKey && now - lastAt < 900 && Math.abs(currentTime - lastTime) < 2) return true;
    lastKey = key; lastAt = now; lastTime = currentTime;
    return false;
  };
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
  Object.defineProperty(document, "visibilityState", { get: () => "visible" });
  Object.defineProperty(document, "hidden", { get: () => false });
  document.addEventListener("visibilitychange", (e) => e.stopImmediatePropagation(), true);
  let broken = false;
  setInterval(() => {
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
