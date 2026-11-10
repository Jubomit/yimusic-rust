// Motor de reprodução: janela OCULTA com music.youtube.com (player real, toca a faixa inteira).
// O renderer comanda por IPC e recebe estado/espectro; cookies nunca saem do processo principal.
const { BrowserWindow, session, ipcMain } = require("electron");
const path = require("path");
const crypto = require("crypto");
// [FEATURE:DOWNLOADS] INÍCIO — inclui isLocalMediaUrl para reprodução offline em yimusic-media://
const { parseCookieString, isHttpOnlyCookieName, isRotatingCookieName, applyRotatedCookies, isVideoId, isLocalMediaUrl, createRateLimiter } = require("./security-utils.cjs");
// [FEATURE:DOWNLOADS] FIM

const PARTITION = "ytm_player"; // sem "persist:" → cookies só em memória (Zero-Plaintext)
const WATCH_URL = "https://music.youtube.com/watch?v=";
const VIDEO_ID_RE = /^[\w-]{11}$/;

let win = null;
let winPromise = null; // criação em andamento (evita duas janelas em cargas concorrentes)
let warmWin = null; // janela oculta aquecida com a próxima faixa da fila (muda até ser promovida)
let warmId = "";
let warmGen = 0;
let syncChain = Promise.resolve(); // sincronização de cookies serializada
let sessionReady = false;
let epoch = 0; // incrementa em destroy(): descarta criação que ficou para trás
let loadGen = 0; // último pedido de load vence
let deps = null;
let cookieSig = null;
let autoplay = true;
let nowPlayingId = ""; // vídeo carregado na janela ativa: a cota de downloads (#53) nunca o remove
const settings = { eq: [0, 0, 0, 0, 0], preamp: 0, volume: 0.8, normalize: true, rate: 1, compressor: false };

function init(options) {
  deps = options;
  // Limites por canal: mesmos controles do secureHandle (ipc-guard.cjs) — os canais diretos da
  // página remota (música.youtube.com, principal não confiável) não podiam ficar sem medidor
  // (auditoria run-1, player.direct-ipc-unthrottled). O preload também emite por evento de mídia
  // sintético (dispatchEvent), então main precisa do limite próprio.
  const stateLimit = createRateLimiter({ max: 20, windowMs: 1000 });   // player:state (timeupdate legítimo ~4/s)
  const spectrumLimit = createRateLimiter({ max: 40, windowMs: 1000 }); // player:spectrum (desenho ~30/s)
  const actionLimit = createRateLimiter({ max: 10, windowMs: 1000 });   // player:media-action
  const readyLimit = createRateLimiter({ max: 20, windowMs: 1000 });    // player:ready (1x por carga de página)
  // Mensagens vindas da janela oculta ativa ou da janela de pré-carregamento
  ipcMain.handle("player:ready", (event) => {
    if (isPlayerSender(event) && readyLimit()) {
      return { eq: settings.eq, preamp: settings.preamp, volume: settings.volume, normalize: settings.normalize, rate: settings.rate, compressor: settings.compressor, autoplay, preloaded: false };
    }
    if (isWarmSender(event) && readyLimit()) {
      return { eq: settings.eq, preamp: settings.preamp, volume: settings.volume, normalize: settings.normalize, rate: settings.rate, compressor: settings.compressor, autoplay: false, preloaded: true };
    }
    return null;
  });
  ipcMain.on("player:state", (event, state) => {
    if (!isPlayerSender(event) || !stateLimit()) return;
    sendToApp("player:state", sanitizeState(state));
  });
  ipcMain.on("player:media-action", (event, action) => {
    if (!isPlayerSender(event) || typeof action !== "string" || !actionLimit()) return;
    deps.onMediaAction?.(action);
  });
  ipcMain.on("player:spectrum", (event, data) => {
    if (!isPlayerSender(event) || !spectrumLimit() || !(data instanceof Uint8Array) || data.length > 256) return;
    sendToApp("player:spectrum", data);
  });
}

function isPlayerSender(event) {
  return !!win && !win.isDestroyed() && event.sender === win.webContents;
}

function isWarmSender(event) {
  return !!warmWin && !warmWin.isDestroyed() && event.sender === warmWin.webContents;
}

function destroyWarm() {
  warmGen += 1;
  warmId = "";
  if (warmWin && !warmWin.isDestroyed()) warmWin.destroy();
  warmWin = null;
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
          sameSite: "no_restriction",
          // Restaura o HttpOnly da origem nos cookies de sessão (a cópia name=value perde a flag)
          httpOnly: isHttpOnlyCookieName(name)
        });
      } catch (err) {
        deps.onError(new Error(`Cookie "${name}" recusado no player: ${err?.message}`));
      }
    }
  }
  if (myEpoch === epoch) cookieSig = sig; // sem cookie (ex.: login por código): toca anônimo
}

// A página do YouTube na janela oculta rotaciona __Secure-*PSIDTS/PSIDCC (e SIDCC) só na partição em memória.
// Sem gravar de volta, o cofre fica com o valor antigo e o Google invalida a sessão em poucos dias/horas.
let rotationTimer = null;
function watchCookieRotation(ses) {
  ses.cookies.on("changed", (_event, cookie, _cause, removed) => {
    if (removed || !cookie || !isRotatingCookieName(cookie.name)) return;
    if (!/(^|\.)youtube\.com$/.test(String(cookie.domain || ""))) return;
    const myEpoch = epoch;
    clearTimeout(rotationTimer);
    rotationTimer = setTimeout(() => {
      persistRotatedCookies(ses, myEpoch).catch((err) => deps.onError(new Error(`Rotação de cookies: ${err?.message}`)));
    }, 3000);
  });
}

async function persistRotatedCookies(ses, myEpoch) {
  if (myEpoch !== epoch || !deps.saveSession) return;
  const raw = deps.sessionProvider();
  if (typeof raw !== "string" || !raw) return; // sem sessão no cofre (logout/purga): nunca recria
  const live = await ses.cookies.get({ url: "https://music.youtube.com" });
  if (myEpoch !== epoch || deps.sessionProvider() !== raw) return; // purga ou login novo durante a leitura
  const merged = applyRotatedCookies(raw, live.filter((c) => isRotatingCookieName(c.name)));
  if (!merged) return;
  deps.saveSession(merged);
  // O player já tem esses valores: o próximo syncCookies não precisa limpar e recopiar
  cookieSig = crypto.createHash("sha256").update(merged).digest("hex");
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

async function spawnWindow({ muted = false, warm = false } = {}) {
  const myEpoch = epoch;
  const ses = session.fromPartition(PARTITION);
  if (!sessionReady) {
    sessionReady = true;
    ses.setUserAgent(deps.userAgent);
    ses.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
    ses.setPermissionCheckHandler(() => false);
    ses.setDevicePermissionHandler(() => false);
    ses.on("will-download", (event) => event.preventDefault());
    watchCookieRotation(ses);
    // [FEATURE:DOWNLOADS] INÍCIO — protocolo local para tocar áudio offline com a mesma cadeia Web Audio DSP
    ses.protocol.handle("yimusic-media", (req) =>
      deps.handlePlayerMediaRequest ? deps.handlePlayerMediaRequest(req) : new Response("Not Found", { status: 404 })
    );
    // [FEATURE:DOWNLOADS] FIM
  }
  await syncCookies(ses);
  if (myEpoch !== epoch) throw new Error("Player encerrado antes de iniciar.");

  const w = new BrowserWindow({
    show: deps.showWindow && !muted,
    width: 1100,
    height: 720,
    title: "YiMusic — Player (debug)",
    skipTaskbar: !deps.showWindow || muted,
    webPreferences: {
      session: ses,
      preload: path.join(__dirname, "player-preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      webSecurity: true,
      // Janela warm: throttling ativo (oculta, só pré-carrega). Ativa: throttling off.
      backgroundThrottling: warm,
      autoplayPolicy: "no-user-gesture-required",
      spellcheck: false,
      devTools: deps.isDev
    }
  });
  w.webContents.setUserAgent(deps.userAgent);
  if (muted) w.webContents.setAudioMuted(true);

  // A janela só navega em hosts Google/YouTube; pop-ups negados
  const guard = (event, url) => {
    // [FEATURE:DOWNLOADS] INÍCIO — permite também yimusic-media://local/... na janela oculta
    if (!deps.isAllowedUrl(url) && !isLocalMediaUrl(url)) event.preventDefault();
    // [FEATURE:DOWNLOADS] FIM
  };
  w.webContents.on("will-navigate", guard);
  w.webContents.on("will-redirect", guard);
  w.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  // A página do YouTube registra beforeunload depois de tocar; o padrão do Electron cancela a navegação
  // e a troca de faixa falhava (a faixa velha seguia tocando)
  w.webContents.on("will-prevent-unload", (e) => e.preventDefault());
  w.webContents.on("render-process-gone", (_e, details) => {
    if (warmWin === w) {
      warmWin = null;
      warmId = "";
      if (!w.isDestroyed()) w.destroy();
      return;
    }
    if (win !== w) return;
    deps.onError(new Error(`Player encerrado: ${details?.reason || "motivo desconhecido"}`));
    win = null;
    if (!w.isDestroyed()) w.destroy();
    sendToApp("player:state", sanitizeState({ error: "O player do YouTube Music foi encerrado." }));
  });
  // Uma janela antiga fechando não pode zerar a referência da janela nova
  w.on("closed", () => {
    if (win === w) win = null;
    if (warmWin === w) {
      warmWin = null;
      warmId = "";
    }
  });
  return w;
}

async function createWindow() {
  const w = await spawnWindow({ muted: false });
  win = w;
  return w;
}

// net::ERR_ABORTED (-3). No Electron 44 a mensagem pode vir sem o nome: " (-3) loading '...'"
function isAbortError(err) {
  return err?.code === "ERR_ABORTED" || err?.errno === -3 || /ERR_ABORTED|\(-3\)/.test(String(err?.message));
}

// Pré-aquece a próxima faixa em uma 2ª janela oculta totalmente muda; descartada se a fila mudar
async function preload(videoId) {
  if (!isVideoId(videoId)) {
    destroyWarm();
    return;
  }
  // [FEATURE:DOWNLOADS] INÍCIO — faixa já baixada carrega localmente em milissegundos, dispensa warmWin
  if (deps?.resolveOfflineUrl?.(videoId)) {
    destroyWarm();
    return;
  }
  // [FEATURE:DOWNLOADS] FIM
  if (warmWin && !warmWin.isDestroyed() && warmId === videoId) return;
  destroyWarm();
  const myGen = ++warmGen;
  const myEpoch = epoch;
  try {
    const w = await spawnWindow({ muted: true, warm: true });
    if (myGen !== warmGen || myEpoch !== epoch) {
      if (!w.isDestroyed()) w.destroy();
      return;
    }
    warmWin = w;
    warmId = videoId;
    await w.loadURL(WATCH_URL + videoId);
  } catch {
    if (warmWin && myGen === warmGen) destroyWarm();
  }
}

async function load(videoId, shouldAutoplay) {
  if (!isVideoId(videoId)) throw new Error("Faixa inválida.");
  const gen = ++loadGen;
  nowPlayingId = videoId; // último pedido de carga vence (a cota de downloads protege esta faixa)
  // Antes dos awaits: um pause/play dado enquanto a janela abre vale mais que o pedido de carga (não pode ser sobrescrito depois)
  autoplay = shouldAutoplay !== false;
  // [FEATURE:DOWNLOADS] INÍCIO — caminho prioritário offline: toca do disco local sem rede e sem anúncios
  const offlineUrl = deps?.resolveOfflineUrl?.(videoId);
  if (offlineUrl) {
    destroyWarm();
    const w = await ensureWindow();
    if (gen !== loadGen) return;
    if (w.isDestroyed()) throw new Error("O player foi encerrado.");
    try {
      await w.loadURL(offlineUrl);
    } catch (err) {
      if (!isAbortError(err)) throw err;
    }
    return;
  }
  // [FEATURE:DOWNLOADS] FIM

  // Caminho rápido: a faixa já está aquecida em warmWin -> promove sem esperar navegação e libera o heap da janela anterior
  if (warmWin && !warmWin.isDestroyed() && warmId === videoId) {
    const promoted = warmWin;
    warmWin = null;
    warmId = "";
    warmGen += 1;
    const old = win;
    win = promoted;
    if (old && old !== promoted && !old.isDestroyed()) old.destroy();
    promoted.webContents.setAudioMuted(false);
    // Janela warm promovida: reativa o pipeline completo (throttling off) antes de tocar
    promoted.webContents.setBackgroundThrottling(false);
    if (deps.showWindow) promoted.showInactive();
    promoted.webContents.send("player:cmd", {
      type: "activate",
      value: {
        eq: settings.eq,
        preamp: settings.preamp,
        volume: settings.volume,
        normalize: settings.normalize,
        rate: settings.rate,
        compressor: settings.compressor,
        autoplay
      }
    });
    return;
  }
  destroyWarm();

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
  if (type === "preamp") settings.preamp = Math.max(-12, Math.min(12, Number(value) || 0));
  if (type === "normalize") settings.normalize = value === true;
  if (type === "rate") settings.rate = Math.min(2, Math.max(0.5, Number(value) || 1));
  if (type === "compressor") settings.compressor = value === true;
  const sent =
    type === "volume"
      ? settings.volume
      : type === "eq"
        ? settings.eq
        : type === "preamp"
          ? settings.preamp
          : type === "normalize"
            ? settings.normalize
            : type === "rate"
              ? settings.rate
              : type === "compressor"
                ? settings.compressor
                : value;
  if (win && !win.isDestroyed()) win.webContents.send("player:cmd", { type, value: sent });
}

// Logout/pânico/saída: fecha a janela e esquece os cookies copiados.
// Devolve false se a limpeza da partição falhou (a purga relata ao usuário).
async function destroy({ wipe = false } = {}) {
  epoch += 1;
  loadGen += 1;
  nowPlayingId = "";
  destroyWarm();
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

module.exports = { init, load, preload, command, destroy, nowPlayingId: () => nowPlayingId };
