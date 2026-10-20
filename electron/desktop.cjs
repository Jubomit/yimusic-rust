// Integração com o Windows: bandeja, botões da miniatura da barra de tarefas, progresso no ícone,
// fechar para a bandeja e ações de mídia (teclas/SMTC, miniatura, bandeja) repassadas ao renderer.
// O renderer informa o estado da reprodução por "desktop:playback" e as preferências por "desktop:prefs".
const { app, Tray, Menu, nativeImage, ipcMain } = require("electron");
const path = require("path");

const ACTIONS = new Set(["play", "pause", "toggle", "next", "previous"]);

let deps = null;
let tray = null;
let quitting = false;
let playback = { playing: false, hasTrack: false, title: "", artist: "", progress: -1 };
const prefs = { closeToTray: false, taskbarProgress: true };

// Ícones da miniatura desenhados em código (BGRA, 4x4 de superamostragem): sem arquivos extras no pacote
function glyph(kind, size = 32) {
  const S = 4;
  const buf = Buffer.alloc(size * size * 4);
  const inTri = (x, y, ax, ay, bx, by, cx, cy) => {
    const d = (px, py, qx, qy, rx, ry) => (px - rx) * (qy - ry) - (qx - rx) * (py - ry);
    const d1 = d(x, y, ax, ay, bx, by);
    const d2 = d(x, y, bx, by, cx, cy);
    const d3 = d(x, y, cx, cy, ax, ay);
    return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
  };
  const rect = (x, y, x0, y0, x1, y1) => x >= x0 && x <= x1 && y >= y0 && y <= y1;
  // Coordenadas normalizadas 0..1
  const shapes = {
    play: (x, y) => inTri(x, y, 0.3, 0.2, 0.3, 0.8, 0.8, 0.5),
    pause: (x, y) => rect(x, y, 0.27, 0.2, 0.43, 0.8) || rect(x, y, 0.57, 0.2, 0.73, 0.8),
    next: (x, y) => inTri(x, y, 0.22, 0.22, 0.22, 0.78, 0.64, 0.5) || rect(x, y, 0.66, 0.22, 0.78, 0.78),
    previous: (x, y) => inTri(x, y, 0.78, 0.22, 0.78, 0.78, 0.36, 0.5) || rect(x, y, 0.22, 0.22, 0.34, 0.78)
  };
  const hit = shapes[kind];
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let n = 0;
      for (let sy = 0; sy < S; sy++) {
        for (let sx = 0; sx < S; sx++) {
          if (hit((px + (sx + 0.5) / S) / size, (py + (sy + 0.5) / S) / size)) n++;
        }
      }
      const a = Math.round((255 * n) / (S * S));
      const i = (py * size + px) * 4;
      buf[i] = 255;
      buf[i + 1] = 255;
      buf[i + 2] = 255;
      buf[i + 3] = a;
    }
  }
  return nativeImage.createFromBitmap(buf, { width: size, height: size, scaleFactor: 2 });
}

let icons = null;
const getIcons = () => (icons ??= { play: glyph("play"), pause: glyph("pause"), next: glyph("next"), previous: glyph("previous") });

function appIcon() {
  const img = nativeImage.createFromPath(path.join(__dirname, "../build/icon.png"));
  return img.isEmpty() ? nativeImage.createEmpty() : img.resize({ width: 16, height: 16, quality: "best" });
}

// Bloqueado por PIN: bandeja, miniatura e teclas de mídia não mostram nem comandam nada
const isLocked = () => !!deps?.isLocked?.();

function sendAction(action) {
  if (!ACTIONS.has(action) || isLocked()) return;
  const w = deps.getMainWindow();
  if (w && !w.isDestroyed()) w.webContents.send("desktop:media-action", action);
}

function showWindow() {
  const w = deps?.getMainWindow();
  if (!w || w.isDestroyed()) return;
  if (w.isMinimized()) w.restore();
  w.show();
  w.focus();
}

function updateThumbar() {
  const w = deps.getMainWindow();
  if (!w || w.isDestroyed() || process.platform !== "win32") return;
  const ic = getIcons();
  const flags = playback.hasTrack && !isLocked() ? [] : ["disabled"];
  try {
    w.setThumbarButtons([
      { tooltip: "Anterior", icon: ic.previous, flags, click: () => sendAction("previous") },
      {
        tooltip: playback.playing ? "Pausar" : "Tocar",
        icon: playback.playing ? ic.pause : ic.play,
        flags,
        click: () => sendAction("toggle")
      },
      { tooltip: "Próxima", icon: ic.next, flags, click: () => sendAction("next") }
    ]);
  } catch {
    // janela ainda não mostrada: o próximo estado tenta de novo
  }
}

function updateProgress() {
  const w = deps.getMainWindow();
  if (!w || w.isDestroyed()) return;
  if (!prefs.taskbarProgress || !playback.hasTrack || playback.progress < 0 || isLocked()) {
    w.setProgressBar(-1);
    return;
  }
  w.setProgressBar(Math.min(1, playback.progress), { mode: playback.playing ? "normal" : "paused" });
}

function updateTray() {
  if (!tray) return;
  const locked = isLocked();
  const hasTrack = playback.hasTrack && !locked;
  const label = locked
    ? "Bloqueado"
    : playback.hasTrack
      ? `${playback.title}${playback.artist ? ` — ${playback.artist}` : ""}`
      : "Nada tocando";
  tray.setToolTip(`YiMusic\n${label}`.slice(0, 127));
  tray.setContextMenu(
    Menu.buildFromTemplate([
      { label: label.slice(0, 60), enabled: false },
      { type: "separator" },
      { label: playback.playing ? "Pausar" : "Tocar", enabled: hasTrack, click: () => sendAction("toggle") },
      { label: "Próxima", enabled: hasTrack, click: () => sendAction("next") },
      { label: "Anterior", enabled: hasTrack, click: () => sendAction("previous") },
      { type: "separator" },
      { label: "Mostrar o YiMusic", click: showWindow },
      { label: "Sair", click: () => quit() }
    ])
  );
}

function quit() {
  quitting = true;
  app.quit();
}

// eslint-disable-next-line no-control-regex
const str = (v, max) => (typeof v === "string" ? v.slice(0, max * 4).replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, max) : "");

function init(options) {
  deps = options;
  app.on("before-quit", () => {
    quitting = true;
  });

  try {
    tray = new Tray(appIcon());
    tray.on("click", showWindow);
    updateTray();
  } catch (err) {
    deps.onError?.(new Error(`Bandeja indisponível: ${err?.message}`));
  }

  ipcMain.on("desktop:playback", (event, s) => {
    if (!deps.isTrustedSender(event) || !s || typeof s !== "object") return;
    const next = {
      playing: s.playing === true,
      hasTrack: s.hasTrack === true,
      title: str(s.title, 120),
      artist: str(s.artist, 120),
      progress: Number.isFinite(s.progress) ? Math.max(-1, Math.min(1, s.progress)) : -1
    };
    const changed =
      next.playing !== playback.playing ||
      next.hasTrack !== playback.hasTrack ||
      next.title !== playback.title ||
      next.artist !== playback.artist;
    playback = next;
    if (changed) {
      updateThumbar();
      updateTray();
    }
    updateProgress();
  });

  ipcMain.on("desktop:prefs", (event, p) => {
    if (!deps.isTrustedSender(event) || !p || typeof p !== "object") return;
    if (typeof p.closeToTray === "boolean") prefs.closeToTray = p.closeToTray && !!tray;
    if (typeof p.taskbarProgress === "boolean") prefs.taskbarProgress = p.taskbarProgress;
    updateProgress();
  });
}

// Chamado pelo main ao criar a janela principal
function attachWindow(w) {
  w.on("close", (event) => {
    // Fechar para a bandeja: a janela some e o player oculto continua tocando
    if (prefs.closeToTray && !quitting && tray) {
      event.preventDefault();
      w.hide();
    }
  });
  // Logoff/desligamento do Windows: não segura o encerramento com "fechar para a bandeja"
  w.on("session-end", () => {
    quitting = true;
  });
  w.once("ready-to-show", updateThumbar);
  w.webContents.on("did-finish-load", updateThumbar);
}

// O main avisa quando o app trava/destrava: esconde ou volta a mostrar título, botões e progresso
function refresh() {
  if (!deps) return;
  updateThumbar();
  updateTray();
  updateProgress();
}

// Ação de mídia vinda da janela oculta do player (teclas de mídia / painel de mídia do Windows)
const mediaAction = (action) => sendAction(action);

function destroy() {
  if (tray && !tray.isDestroyed()) tray.destroy();
  tray = null;
}

module.exports = { init, attachWindow, mediaAction, showWindow, refresh, destroy };
