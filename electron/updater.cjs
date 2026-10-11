const { app } = require("electron");

const CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;

// Auto-update via GitHub Releases (electron-updater). Só ativo no app instalado.
// Estado enviado ao renderer: { state, version?, percent?, error? }
// state: idle | checking | available | not-available | downloading | downloaded | error | disabled
function registerUpdater({ secureHandle, getWindow, enabled, onError }) {
  let status = { state: enabled ? "idle" : "disabled" };
  let autoUpdater = null;

  const publish = (next) => {
    status = next;
    const win = getWindow();
    if (win && !win.isDestroyed()) win.webContents.send("update:status", status);
  };

  const check = async () => {
    if (!autoUpdater) return status;
    try {
      await autoUpdater.checkForUpdates();
    } catch (err) {
      onError?.(err);
      publish({ state: "error", error: "Não foi possível verificar atualizações." });
    }
    return status;
  };

  if (enabled) {
    try {
      ({ autoUpdater } = require("electron-updater"));
      autoUpdater.autoDownload = true;
      autoUpdater.autoInstallOnAppQuit = true;
      autoUpdater.on("checking-for-update", () => publish({ state: "checking" }));
      autoUpdater.on("update-available", (info) => publish({ state: "available", version: info.version }));
      autoUpdater.on("update-not-available", () => publish({ state: "not-available" }));
      autoUpdater.on("download-progress", (p) =>
        publish({ state: "downloading", version: status.version, percent: Math.round(p.percent) })
      );
      autoUpdater.on("update-downloaded", (info) => publish({ state: "downloaded", version: info.version }));
      autoUpdater.on("error", (err) => {
        onError?.(err);
        publish({ state: "error", error: "Falha ao atualizar." });
      });
      setTimeout(check, 10_000);
      setInterval(check, CHECK_INTERVAL_MS);
    } catch (err) {
      autoUpdater = null;
      status = { state: "disabled" };
      onError?.(err);
    }
  }

  secureHandle("update:get-version", () => ({ version: app.getVersion(), status }));
  secureHandle("update:check", () => check());
  secureHandle("update:install", () => {
    if (autoUpdater && status.state === "downloaded") autoUpdater.quitAndInstall();
  });
}

module.exports = { registerUpdater };
