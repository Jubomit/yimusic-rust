// Motor de reprodução: janela OCULTA com music.youtube.com (player real, toca a faixa inteira).
// O renderer comanda por IPC e recebe estado/espectro; cookies nunca saem do processo principal.
const { BrowserWindow, session, ipcMain } = require("electron");
const path = require("path");
const crypto = require("crypto");
const { parseCookieString, isVideoId } = require("./security-utils.cjs");

const PARTITION = "ytm_player"; // sem "persist:" → cookies só em memória (Zero-Plaintext)
const WATCH_URL = "https://music.youtube.com/watch?v=";
const VIDEO_ID_RE = /^[\w-]{11}$/;

let win = null;
let winPromise = null; // criação em andamento (evita duas janelas em cargas concorrentes)
let syncChain = Promise.resolve(); // sincronização de cookies serializada
let sessionReady = false;
let epoch = 0; // incrementa em destroy(): descarta criação que ficou para trás
let loadGen = 0; // último pedido de load vence
let deps = null;
let cookieSig = null;
let autoplay = true;
const settings = { eq: [0, 0, 0, 0, 0], volume: 0.8, normalize: true };

function init(options) {
  deps = options;
  // Mensagens vindas da janela oculta (nunca do renderer principal)
  ipcMain.handle("player:ready", (event) => {
    if (!isPlayerSender(event)) return null;
    return { eq: settings.eq, volume: settings.volume, normalize: settings.normalize, autoplay };
  });
  ipcMain.on("player:state", (event, state) => {
    if (!isPlayerSender(event)) return;
    sendToApp("player:state", sanitizeState(state));
  });
  ipcMain.on("player:media-action", (event, action) => {
    if (!isPlayerSender(event) || typeof action !== "string") return;
    deps.onMediaAction?.(action);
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
    unavailable: s.unavailable === true,
    error: typeof s.error === "string" ? s.error.slice(0, 200) : ""
  };
}

// Copia a sessão por cookie do cofre para a partição em memória do player.
// Serializada: duas chamadas concorrentes não pulam a escrita nem a deixam pela metade.
function syncCookies(ses) {
  const run = syncChain.then(() => doSyncCookies(ses));
  syncChain = run.catch(() => {});
  return run;
}

async function doSyncCookies(ses) {
  const raw = deps.sessionProvider();
  const cookie = typeof raw === "string" ? raw : "";
  // Hash completo: tamanho + final do cookie colidia entre sessões (mesmo comprimento, mesmo último cookie)
  const sig = cookie ? crypto.createHash("sha256").update(cookie).digest("hex") : "anon";
  if (sig === cookieSig) return;

  cookieSig = null; // só vale de novo depois de todos os cookies escritos
  const myEpoch = epoch;
  await ses.clearStorageData({ storages: ["cookies"] });
  if (cookie) {
    // Só pares nome/valor bem formados (descarta tentativa de injetar atributos no cookie)
    for (const { name, value } of parseCookieString(cookie)) {
      // Purga no meio da cópia: os cookies que faltam não podem ser gravados depois da limpeza
      if (myEpoch !== epoch) return;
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
  if (myEpoch === epoch) cookieSig = sig; // sem cookie (ex.: login por código): toca anônimo
}

function ensureWindow() {
  if (win && !win.isDestroyed()) return Promise.resolve(win);
  if (!winPromise) {
    winPromise = createWindow().finally(() => {
      winPromise = null;
    });
  }
  return winPromise;
}

async function createWindow() {
  const myEpoch = epoch;
  const ses = session.fromPartition(PARTITION);
  if (!sessionReady) {
    sessionReady = true;
    ses.setUserAgent(deps.userAgent);
    ses.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
    ses.setPermissionCheckHandler(() => false);
    ses.setDevicePermissionHandler(() => false);
    ses.on("will-download", (event) => event.preventDefault());
  }
  await syncCookies(ses);
  if (myEpoch !== epoch) throw new Error("Player encerrado antes de iniciar.");

  const w = new BrowserWindow({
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
  win = w;
  w.webContents.setUserAgent(deps.userAgent);

  // A janela só navega em hosts Google/YouTube; pop-ups negados
  const guard = (event, url) => {
    if (!deps.isAllowedUrl(url)) event.preventDefault();
  };
  w.webContents.on("will-navigate", guard);
  w.webContents.on("will-redirect", guard);
  w.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  // A página do YouTube registra beforeunload depois de tocar; o padrão do Electron cancela a navegação
  // e a troca de faixa falhava (a faixa velha seguia tocando)
  w.webContents.on("will-prevent-unload", (e) => e.preventDefault());
  w.webContents.on("render-process-gone", (_e, details) => {
    deps.onError(new Error(`Player encerrado: ${details?.reason || "motivo desconhecido"}`));
    // Janela com renderer morto não responde a comando nenhum: descarta, o próximo load recria
    if (win === w) win = null;
    if (!w.isDestroyed()) w.destroy();
    sendToApp("player:state", sanitizeState({ error: "O player do YouTube Music foi encerrado." }));
  });
  // Uma janela antiga fechando não pode zerar a referência da janela nova
  w.on("closed", () => {
    if (win === w) win = null;
  });
  return w;
}

// net::ERR_ABORTED (-3). No Electron 44 a mensagem pode vir sem o nome: " (-3) loading '...'"
function isAbortError(err) {
  return err?.code === "ERR_ABORTED" || err?.errno === -3 || /ERR_ABORTED|\(-3\)/.test(String(err?.message));
}

async function load(videoId, shouldAutoplay) {
  if (!isVideoId(videoId)) throw new Error("Faixa inválida.");
  const gen = ++loadGen;
  // Antes dos awaits: um pause/play dado enquanto a janela abre vale mais que o pedido de carga (não pode ser sobrescrito depois)
  autoplay = shouldAutoplay !== false;
  const w = await ensureWindow();
  await syncCookies(session.fromPartition(PARTITION)); // troca de conta entre faixas
  if (gen !== loadGen) return; // pedido mais novo assumiu: o último vence
  if (w.isDestroyed()) throw new Error("O player foi encerrado.");
  try {
    await w.loadURL(WATCH_URL + videoId);
  } catch (err) {
    if (!isAbortError(err)) throw err;
    // ERR_ABORTED legítimo = pedido mais novo interrompeu este. Se este ainda é o último, a navegação
    // foi bloqueada (ex.: redirecionamento para host fora da lista) e a faixa antiga segue tocando.
    if (gen === loadGen && !w.isDestroyed() && !w.webContents.getURL().includes(`v=${videoId}`)) {
      throw new Error("Não foi possível carregar a faixa no player.");
    }
  }
}

function command(type, value) {
  // Play/pause durante a navegação (página nova ainda sem preload) não se perde: o player:ready repassa
  if (type === "play") autoplay = true;
  if (type === "pause") autoplay = false;
  if (type === "volume") settings.volume = Math.max(0, Math.min(1, Number(value) || 0));
  if (type === "eq" && Array.isArray(value)) settings.eq = value.slice(0, 5).map((g) => Number(g) || 0);
  if (type === "normalize") settings.normalize = value === true;
  const sent = type === "volume" ? settings.volume : type === "eq" ? settings.eq : type === "normalize" ? settings.normalize : value;
  if (win && !win.isDestroyed()) win.webContents.send("player:cmd", { type, value: sent });
}

// Logout/pânico/saída: fecha a janela e esquece os cookies copiados.
// Devolve false se a limpeza da partição falhou (a purga relata ao usuário).
async function destroy({ wipe = false } = {}) {
  epoch += 1;
  loadGen += 1;
  if (win && !win.isDestroyed()) win.destroy();
  win = null;
  if (!wipe) return true;
  let ok = true;
  try {
    // Cópia de cookies em andamento para no próximo cookie (epoch mudou); espera ela sair antes de limpar
    await syncChain;
    const ses = session.fromPartition(PARTITION);
    await ses.clearStorageData();
    await ses.clearCache();
    await ses.clearAuthCache();
    await ses.clearHostResolverCache();
  } catch (err) {
    ok = false;
    deps?.onError(err);
  }
  cookieSig = null;
  return ok;
}

module.exports = { init, load, command, destroy };
