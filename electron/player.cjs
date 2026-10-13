// Motor de reprodução: janela OCULTA com music.youtube.com (player real, toca a faixa inteira).
// O renderer comanda por IPC e recebe estado/espectro; cookies nunca saem do processo principal.
const { BrowserWindow, session, ipcMain } = require("electron");
const path = require("path");
const { parseCookieString, isVideoId } = require("./security-utils.cjs");

const PARTITION = "ytm_player"; // sem "persist:" → cookies só em memória (Zero-Plaintext)
const WATCH_URL = "https://music.youtube.com/watch?v=";
const VIDEO_ID_RE = /^[\w-]{11}$/;

let win = null;
let deps = null;
let cookieSig = null;
let autoplay = true;
const settings = { eq: [0, 0, 0, 0, 0], volume: 0.8 };

function init(options) {
  deps = options;
  // Mensagens vindas da janela oculta (nunca do renderer principal)
  ipcMain.handle("player:ready", (event) => {
    if (!isPlayerSender(event)) return null;
    return { eq: settings.eq, volume: settings.volume, autoplay };
  });
  ipcMain.on("player:state", (event, state) => {
    if (!isPlayerSender(event)) return;
    sendToApp("player:state", sanitizeState(state));
  });
  ipcMain.on("player:spectrum", (event, data) => {
    if (!isPlayerSender(event) || !(data instanceof Uint8Array) || data.length > 256) return;
    sendToApp("player:spectrum", data);
  });
}

function isPlayerSender(event) {
  return !!win && !win.isDestroyed() && event.sender === win.webContents;
}

function sendToApp(channel, payload) {
  const main = deps.getMainWindow();
  if (main && !main.isDestroyed()) main.webContents.send(channel, payload);
}

const num = (v) => (Number.isFinite(v) ? v : 0);

function sanitizeState(s = {}) {
  return {
    videoId: typeof s.videoId === "string" && VIDEO_ID_RE.test(s.videoId) ? s.videoId : "",
    playing: s.playing === true,
    currentTime: num(s.currentTime),
    duration: num(s.duration),
    buffering: s.buffering === true,
    ad: s.ad === true,
    ended: s.ended === true,
    error: typeof s.error === "string" ? s.error.slice(0, 200) : ""
  };
}

// Copia a sessão por cookie do cofre para a partição em memória do player
async function syncCookies(ses) {
  const raw = deps.sessionProvider();
  const cookie = typeof raw === "string" ? raw : "";
  const sig = cookie ? `${cookie.length}:${cookie.slice(-24)}` : "anon";
  if (sig === cookieSig) return;

  await ses.clearStorageData({ storages: ["cookies"] });
  cookieSig = sig;
  if (!cookie) return; // sem cookie (ex.: login por código): toca anônimo

  // Só pares nome/valor bem formados (descarta tentativa de injetar atributos no cookie)
  for (const { name, value } of parseCookieString(cookie)) {
    const hostOnly = name.startsWith("__Host-");
    try {
      await ses.cookies.set({
        url: "https://music.youtube.com",
        name,
        value,
        ...(hostOnly ? {} : { domain: ".youtube.com" }),
        path: "/",
        secure: true,
        sameSite: "no_restriction"
      });
    } catch (err) {
      deps.onError(new Error(`Cookie "${name}" recusado no player: ${err?.message}`));
    }
  }
}

async function ensureWindow() {
  if (win && !win.isDestroyed()) return win;

  const ses = session.fromPartition(PARTITION);
  ses.setUserAgent(deps.userAgent);
  ses.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
  ses.setPermissionCheckHandler(() => false);
  ses.setDevicePermissionHandler(() => false);
  ses.on("will-download", (event) => event.preventDefault());
  await syncCookies(ses);

  win = new BrowserWindow({
    show: deps.showWindow,
    width: 1100,
    height: 720,
    title: "YiMusic — Player (debug)",
    skipTaskbar: !deps.showWindow,
    webPreferences: {
      session: ses,
      preload: path.join(__dirname, "player-preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      webSecurity: true,
      backgroundThrottling: false,
      autoplayPolicy: "no-user-gesture-required",
      spellcheck: false,
      devTools: deps.isDev
    }
  });
  win.webContents.setUserAgent(deps.userAgent);

  // A janela só navega em hosts Google/YouTube; pop-ups negados
  const guard = (event, url) => {
    if (!deps.isAllowedUrl(url)) event.preventDefault();
  };
  win.webContents.on("will-navigate", guard);
  win.webContents.on("will-redirect", guard);
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  win.webContents.on("render-process-gone", (_e, details) => {
    deps.onError(new Error(`Player encerrado: ${details?.reason || "motivo desconhecido"}`));
    sendToApp("player:state", sanitizeState({ error: "O player do YouTube Music foi encerrado." }));
  });
  win.on("closed", () => {
    win = null;
  });
  return win;
}

async function load(videoId, shouldAutoplay) {
  if (!isVideoId(videoId)) throw new Error("Faixa inválida.");
  autoplay = shouldAutoplay !== false;
  const w = await ensureWindow();
  await syncCookies(session.fromPartition(PARTITION)); // troca de conta entre faixas
  try {
    await w.loadURL(WATCH_URL + videoId);
  } catch (err) {
    // ERR_ABORTED = outra faixa foi pedida antes desta terminar de carregar
    if (!String(err?.message).includes("ERR_ABORTED")) throw err;
  }
}

function command(type, value) {
  if (type === "volume") settings.volume = Math.max(0, Math.min(1, Number(value) || 0));
  if (type === "eq" && Array.isArray(value)) settings.eq = value.slice(0, 5).map((g) => Number(g) || 0);
  if (win && !win.isDestroyed()) win.webContents.send("player:cmd", { type, value: type === "volume" ? settings.volume : type === "eq" ? settings.eq : value });
}

// Logout/pânico/saída: fecha a janela e esquece os cookies copiados
async function destroy({ wipe = false } = {}) {
  if (win && !win.isDestroyed()) win.destroy();
  win = null;
  if (wipe) {
    try {
      const ses = session.fromPartition(PARTITION);
      await ses.clearStorageData();
      await ses.clearCache();
    } catch (err) {
      deps?.onError(err);
    }
    cookieSig = null;
  }
}

module.exports = { init, load, command, destroy };
