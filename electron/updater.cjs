const { app } = require("electron");

const CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000;

// Auto-update via GitHub Releases (electron-updater). Só ativo no app instalado.
// Estado enviado ao renderer: { state, version?, percent?, error? }
// state: idle | checking | available | not-available | downloading | downloaded | error | disabled
function registerUpdater({ secureHandle, getWindow, enabled, onError }) {
  let status = { state: enabled ? "idle" : "disabled" };
  let autoUpdater = null;
  let downloadedVersion = null; // atualização pronta: um check posterior que falhe não pode escondê-la

  // HttpError traz todos os cabeçalhos da resposta na mensagem: só a 1ª parte vai para o log
  const reportError = (err) => {
    const message = String(err?.message || err).split("\nHeaders:")[0].trim().slice(0, 300);
    onError?.(new Error(`${err?.statusCode ? `HTTP ${err.statusCode}: ` : ""}${message}`));
  };

  const publish = (next) => {
    if (downloadedVersion && next.state !== "downloaded") return;
    status = next;
    const win = getWindow();
    if (win && !win.isDestroyed()) win.webContents.send("update:status", status);
  };

  const check = async () => {
    if (!autoUpdater || downloadedVersion) return status;
    try {
      await autoUpdater.checkForUpdates();
    } catch {
      // Já registrado pelo evento "error" (o electron-updater emite e também rejeita a promise)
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
      autoUpdater.on("update-downloaded", (info) => {
        downloadedVersion = info.version;
        publish({ state: "downloaded", version: info.version });
      });
      autoUpdater.on("error", (err) => {
        reportError(err);
        publish({ state: "error", error: "Falha ao atualizar." });
      });
      setTimeout(check, 10_000);
      setInterval(check, CHECK_INTERVAL_MS);
    } catch (err) {
      autoUpdater = null;
      status = { state: "disabled" };
      reportError(err);
    }
  }

  secureHandle("update:get-version", () => ({ version: app.getVersion(), status }));
  secureHandle("update:check", () => check());
  secureHandle("update:install", () => {
    if (autoUpdater && downloadedVersion) autoUpdater.quitAndInstall();
  });
}

module.exports = { registerUpdater };
