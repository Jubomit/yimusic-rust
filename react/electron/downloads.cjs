// [FEATURE:DOWNLOADS] INÍCIO — Módulo completo de Downloads Offline (Abordagem 1: Interceptação nativa de stream assinado).
// Caso deseje remover a aba Downloads no futuro, apague este arquivo e consulte docs/DOWNLOADS_OFFLINE.md.
const { app, BrowserWindow, session, protocol, nativeImage, dialog } = require("electron");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");
const {
  isVideoId,
  isCoverUrl,
  isPlayerHost,
  isLocalMediaUrl,
  parseCookieString,
  sanitizeDownloadTrack,
  isHttpOnlyCookieName
} = require("./security-utils.cjs");
const { imageSize, dominantColors } = require("./cover-color.cjs");
const { serializeLrc } = require("./lyrics-utils.cjs");
const { planQuotaEviction } = require("./downloads-utils.cjs");
const { netFetch } = require("./app-env.cjs");

const DL_PARTITION = "ytm_downloader"; // Em memória (Zero-Plaintext): nunca persiste cookies em SQLite
const WATCH_URL = "https://music.youtube.com/watch?v=";
const INTERNAL_DL_HEADER = "X-YiMusic-Dl";
const CHUNK_BYTES = 2 * 1024 * 1024; // Fatias de 2 MB no download e no streaming local (fecha FD na hora no Windows)
const DL_CHUNK_BYTES = 1024 * 1024; // googlevideo recusa (403) Range de 2 MB neste URL assinado; 1 MiB passa
const MAX_AUDIO_BYTES =250 * 1024 * 1024; // Teto de segurança por faixa (250 MB)
const MAX_COVER_BYTES = 2 * 1024 * 1024;
const WORKER_IDLE_MS = 15_000; // Destrói a janela oculta de extração após 15 s ociosa (0 MB de RAM parada)
const CAPTURE_TIMEOUT_MS = 30_000;
// #49: retry automático de jobs com erro — 2 tentativas com backoff (30 s e 2 min) antes do erro final
const RETRY_DELAYS_MS = [30_000, 120_000];
// #53: cota de espaço dos downloads (padrão 10 GB; 0 = ilimitado). O toggle visual entra na Fase 11
// (SettingsView), que chamará setQuotaGB com o valor escolhido — aqui ele só nasce validado.
const DEFAULT_QUOTA_GB = 10;
const GB_BYTES = 1024 ** 3;

let deps = null;
let initialized = false;
let entries = new Map(); // videoId -> metadados persistidos em index.json
let queue = []; // [{ track, status: "queued"|"preparing"|"downloading"|"error", progress, receivedBytes, expectedBytes, error }]
let processing = false;
let activeAbort = null;
let activeId = "";
let currentCapture = null; // { id, candidates, onCandidate }
let workerWin = null;
let workerPromise = null;
let workerSessionReady = false;
let workerCookieSig = null;
let workerEpoch = 0;
let idleTimer = null;
let lastEmitAt = 0;
let emitTimer = null;
let retryTimer = null; // #49: acorda o processQueue quando o backoff do retry vence
let quotaGB = DEFAULT_QUOTA_GB; // #53: cota em GB (0 = ilimitado)
let quotaBytes = quotaGB * GB_BYTES;

// Deve rodar ANTES de app.whenReady() em main.cjs
function registerScheme() {
  protocol.registerSchemesAsPrivileged([
    {
      scheme: "yimusic-media",
      privileges: {
        standard: true,
        secure: true,
        supportFetchAPI: true,
        stream: true,
        corsEnabled: true
      }
    }
  ]);
}

function baseDir() {
  return path.join(app.getPath("userData"), "downloads");
}
const audioDir = () => path.join(baseDir(), "audio");
const coversDir = () => path.join(baseDir(), "covers");
const lyricsDir = () => path.join(baseDir(), "lyrics");
const indexPath = () => path.join(baseDir(), "index.json");

function ensureDirs() {
  fs.mkdirSync(audioDir(), { recursive: true });
  fs.mkdirSync(coversDir(), { recursive: true });
  fs.mkdirSync(lyricsDir(), { recursive: true });
}

function audioFilePath(entry) {
  if (!entry || !isVideoId(entry.id)) return "";
  const ext = entry.ext === "m4a" ? "m4a" : "webm";
  return path.join(audioDir(), `${entry.id}.${ext}`);
}

function coverFilePath(id) {
  return isVideoId(id) ? path.join(coversDir(), `${id}.jpg`) : "";
}

function lyricsFilePath(id) {
  return isVideoId(id) ? path.join(lyricsDir(), `${id}.json`) : "";
}

async function writeAtomic(targetPath, data) {
  ensureDirs();
  const tmp = `${targetPath}.${crypto.randomBytes(6).toString("hex")}.tmp`;
  await fs.promises.writeFile(tmp, data);
  await fs.promises.rename(tmp, targetPath);
}

// #Fase4: escrita do índice coalescida — mutações (enqueue/complete/remoção) marcam o
// índice como sujo e um único flush debounced de ~500 ms persiste o estado final.
// No fechamento, o flush síncrono em before-quit (registrado em init) evita perda.
let indexDirty = false;
let indexFlushTimer = null;
function saveIndex() {
  indexDirty = true;
  if (indexFlushTimer) return;
  indexFlushTimer = setTimeout(() => {
    indexFlushTimer = null;
    flushIndex();
  }, 500);
}

async function flushIndex() {
  if (!indexDirty) return;
  indexDirty = false;
  try {
    await writeAtomic(indexPath(), JSON.stringify({ version: 1, tracks: Array.from(entries.values()) }));
  } catch (err) {
    indexDirty = true; // tenta de novo no próximo saveIndex/ciclo
    deps?.onError?.(new Error(`Falha ao salvar índice de downloads: ${err?.message}`));
  }
}

// Flush síncrono do índice pendente ao fechar: dentro da janela do debounce de 500 ms
// o app não perde a última mutação (o processo ainda está vivo durante o before-quit).
function flushIndexSync() {
  if (!indexDirty) return;
  indexDirty = false;
  try {
    ensureDirs();
    const tmp = `${indexPath()}.${crypto.randomBytes(6).toString("hex")}.tmp`;
    fs.writeFileSync(tmp, JSON.stringify({ version: 1, tracks: Array.from(entries.values()) }));
    fs.renameSync(tmp, indexPath());
  } catch (err) {
    deps?.onError?.(new Error(`Falha ao salvar índice de downloads: ${err?.message}`));
  }
}

// Remove resíduos de sessões interrompidas (.part / .tmp) num diretório
async function rmJunkFiles(dir, names) {
  await Promise.all(
    names
      .filter((f) => f.endsWith(".part") || f.endsWith(".tmp"))
      .map((f) => fs.promises.rm(path.join(dir, f), { force: true }).catch(() => {}))
  );
}

async function loadIndex() {
  // #Fase4: 3 readdir em paralelo (root + dirs de conteúdo) substituem os existsSync/statSync por faixa
  const scan = async (dir) => {
    try {
      return await fs.promises.readdir(dir);
    } catch {
      return [];
    }
  };
  const dirs = [baseDir(), audioDir(), coversDir(), lyricsDir()];
  const [rootNames, audioNames, coverNames, lyricsNames] = (await Promise.all(dirs.map(scan))).map((names) => new Set(names));

  // Remove arquivos temporários de sessões interrompidas (.part / .tmp)
  await Promise.all(
    dirs.map((dir, i) =>
      rmJunkFiles(dir, [...[rootNames, audioNames, coverNames, lyricsNames][i]].filter(
        (f) => f.endsWith(".part") || f.endsWith(".tmp")
      ))
    )
  );

  let list = [];
  let indexOk = false;
  try {
    const raw = JSON.parse(await fs.promises.readFile(indexPath(), "utf8"));
    list = Array.isArray(raw?.tracks) ? raw.tracks : [];
    indexOk = true;
  } catch {
    // índice ausente ou corrompido: inicia vazio
  }

  let dirty = false;
  for (const item of list) {
    if (!item || !isVideoId(item.id)) {
      dirty = true;
      continue;
    }
    const ext = item.ext === "m4a" ? "m4a" : "webm";
    // Validação contra os Sets do readdir: sem existsSync/statSync por faixa
    if (!audioNames.has(`${item.id}.${ext}`)) {
      dirty = true;
      continue;
    }
    entries.set(item.id, {
      ...item,
      ext,
      bytes: item.bytes || 0,
      hasCover: coverNames.has(`${item.id}.jpg`),
      hasLyrics: lyricsNames.has(`${item.id}.json`)
    });
  }
  if (dirty) saveIndex();

  // Órfãos: arquivo de faixa sem entrada no índice (crash entre o rename e o saveIndex).
  // Só varre com índice lido com sucesso: índice corrompido não pode apagar a biblioteca.
  if (indexOk) {
    const sweep = (dir, names, re) =>
      [...names]
        .filter((f) => re.test(f) && !entries.has(f.slice(0, 11)))
        .map((f) => fs.promises.rm(path.join(dir, f), { force: true }).catch(() => {}));
    await Promise.all([
      ...sweep(audioDir(), audioNames, /^[\w-]{11}\.(webm|m4a)$/),
      ...sweep(coversDir(), coverNames, /^[\w-]{11}\.jpg$/),
      ...sweep(lyricsDir(), lyricsNames, /^[\w-]{11}\.json$/)
    ]);
  }
}

function init(options) {
  deps = options;
  if (!initialized) {
    initialized = true;
    loadIndex();
    // #Fase4: dentro da janela do debounce, before-quit persiste o índice de forma síncrona
    app.on("before-quit", () => {
      if (indexDirty) flushIndexSync();
    });
  }
}

function toPublicTrack(entry) {
  return {
    id: entry.id,
    title: entry.title,
    artist: entry.artist,
    artists: Array.isArray(entry.artists) ? entry.artists : [],
    album: entry.album || "",
    duration: entry.duration || Math.round(entry.preciseDuration || 0),
    cover: entry.hasCover ? `yimusic-media://local/cover/${entry.id}` : entry.remoteCover || "",
    color: entry.color || "",
    secondaryColor: entry.secondaryColor || "",
    bytes: entry.bytes || 0,
    hasLyrics: Boolean(entry.hasLyrics),
    downloadedAt: entry.downloadedAt || 0,
    offlineReady: true
  };
}

function getState() {
  const tracks = Array.from(entries.values())
    .sort((a, b) => (b.downloadedAt || 0) - (a.downloadedAt || 0))
    .map(toPublicTrack);
  let totalBytes = 0;
  for (const e of entries.values()) totalBytes += e.bytes || 0;
  const queuePublic = queue.map((q) => ({
    id: q.track.id,
    title: q.track.title,
    artist: q.track.artist,
    cover: q.track.cover || "",
    status: q.status,
    progress: q.progress || 0,
    receivedBytes: q.receivedBytes || 0,
    expectedBytes: q.expectedBytes || 0,
    error: q.error || "",
    // #49: job em backoff de retry automático — a UI mostra "tentando de novo" no status
    retrying: Boolean(q.retrying && q.retryAt),
    retryAttempt: q.retryAttempt || 0,
    retryTotal: RETRY_DELAYS_MS.length,
    retryInSeconds: q.retrying && q.retryAt ? Math.max(0, Math.ceil((q.retryAt - Date.now()) / 1000)) : 0
  }));
  return { tracks, queue: queuePublic, totalBytes };
}

function emitState(immediate = false) {
  const send = () => {
    emitTimer = null;
    lastEmitAt = Date.now();
    const main = deps?.getMainWindow?.();
    if (main && !main.isDestroyed() && !deps?.isLocked?.()) {
      main.webContents.send("downloads:state", getState());
    }
  };
  if (immediate) {
    if (emitTimer) clearTimeout(emitTimer);
    send();
    return;
  }
  const elapsed = Date.now() - lastEmitAt;
  if (elapsed >= 120) {
    if (emitTimer) clearTimeout(emitTimer);
    send();
  } else if (!emitTimer) {
    emitTimer = setTimeout(send, 120 - elapsed);
  }
}

function hasOfflineAudio(videoId) {
  if (!isVideoId(videoId)) return false;
  const entry = entries.get(videoId);
  if (!entry) return false;
  const p = audioFilePath(entry);
  return Boolean(p && fs.existsSync(p));
}

function getOfflinePlayerUrl(videoId) {
  return hasOfflineAudio(videoId) ? `yimusic-media://local/player?v=${videoId}` : null;
}

function getLyrics(videoId) {
  if (!isVideoId(videoId)) return null;
  const p = lyricsFilePath(videoId);
  if (!p || !fs.existsSync(p)) return null;
  try {
    const parsed = JSON.parse(fs.readFileSync(p, "utf8"));
    if (Array.isArray(parsed?.lines) && parsed.lines.length > 0) {
      return { lines: parsed.lines, synced: Boolean(parsed.synced) };
    }
  } catch {
    // ignora arquivo corrompido
  }
  return null;
}

// ==========================================
// Protocolo local seguro (yimusic-media://)
// ==========================================
async function readSliceClosed(filePath, start, end) {
  const len = end - start + 1;
  const buf = Buffer.allocUnsafe(len);
  const fh = await fs.promises.open(filePath, "r");
  try {
    const { bytesRead } = await fh.read(buf, 0, len, start);
    return bytesRead === len ? buf : buf.subarray(0, bytesRead);
  } finally {
    await fh.close();
  }
}

async function handleCoverRequest(req) {
  if (deps?.isLocked?.()) return new Response("Locked", { status: 403 });
  if (!isLocalMediaUrl(req.url)) return new Response("Bad Request", { status: 400 });
  const u = new URL(req.url);
  const m = /^\/cover\/([\w-]{11})$/.exec(u.pathname);
  if (!m) return new Response("Not Found", { status: 404 });
  const file = coverFilePath(m[1]);
  if (!file || !fs.existsSync(file)) return new Response("Not Found", { status: 404 });
  try {
    const stat = await fs.promises.stat(file);
    const buf = await readSliceClosed(file, 0, stat.size - 1);
    return new Response(buf, {
      status: 200,
      headers: {
        "Content-Type": "image/jpeg",
        "Content-Length": String(buf.length),
        "Cache-Control": "private, max-age=3600"
      }
    });
  } catch {
    return new Response("Not Found", { status: 404 });
  }
}

async function handlePlayerMediaRequest(req) {
  if (!isLocalMediaUrl(req.url)) return new Response("Bad Request", { status: 400 });
  const u = new URL(req.url);

  if (u.pathname === "/player") {
    const id = u.searchParams.get("v") || "";
    const entry = entries.get(id);
    if (!entry || !hasOfflineAudio(id)) return new Response("Not Found", { status: 404 });
    const lkfsAttr = Number.isFinite(entry.lkfs) ? String(entry.lkfs) : "";
    const durAttr = Number.isFinite(entry.preciseDuration) && entry.preciseDuration > 0 ? String(entry.preciseDuration) : "";
    const html = `<!doctype html><html><head><meta charset="utf-8"><title>YiMusic Offline</title></head><body><video id="offline-video" src="yimusic-media://local/audio/${id}" data-offline="1" data-lkfs="${lkfsAttr}" data-duration="${durAttr}" preload="auto"></video></body></html>`;
    return new Response(html, {
      status: 200,
      headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" }
    });
  }

  if (u.pathname.startsWith("/cover/")) return handleCoverRequest(req);

  const m = /^\/audio\/([\w-]{11})$/.exec(u.pathname);
  if (!m) return new Response("Not Found", { status: 404 });
  const entry = entries.get(m[1]);
  const file = audioFilePath(entry);
  if (!entry || !file || !fs.existsSync(file)) return new Response("Not Found", { status: 404 });

  try {
    const total = (await fs.promises.stat(file)).size;
    if (total <= 0) return new Response("Empty", { status: 404 });
    const mime = entry.ext === "m4a" ? "audio/mp4" : "audio/webm";
    const rangeHeader = req.headers.get("range");

    if (rangeHeader) {
      const rm = /^bytes=(\d+)-(\d*)$/.exec(rangeHeader.trim());
      if (!rm) {
        return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${total}` } });
      }
      const start = Number(rm[1]);
      if (start >= total) {
        return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${total}` } });
      }
      const requestedEnd = rm[2] ? Math.min(Number(rm[2]), total - 1) : total - 1;
      // Limita cada resposta parcial a 2 MB e fecha o FD na hora (evita EBUSY no Windows ao excluir arquivo)
      const end = Math.min(requestedEnd, start + CHUNK_BYTES - 1, total - 1);
      const buf = await readSliceClosed(file, start, end);
      return new Response(buf, {
        status: 206,
        headers: {
          "Content-Type": mime,
          "Accept-Ranges": "bytes",
          "Content-Range": `bytes ${start}-${start + buf.length - 1}/${total}`,
          "Content-Length": String(buf.length),
          "Cache-Control": "no-store"
        }
      });
    }

    const end = Math.min(total - 1, CHUNK_BYTES * 4 - 1);
    const buf = await readSliceClosed(file, 0, end);
    const full = buf.length === total;
    return new Response(buf, {
      status: full ? 200 : 206,
      headers: {
        "Content-Type": mime,
        "Accept-Ranges": "bytes",
        ...(full ? {} : { "Content-Range": `bytes 0-${buf.length - 1}/${total}` }),
        "Content-Length": String(buf.length),
        "Cache-Control": "no-store"
      }
    });
  } catch {
    return new Response("Internal Error", { status: 500 });
  }
}

// ==========================================
// Janela oculta isolada para extração de URL assinada com PO Token
// ==========================================
async function syncWorkerCookies(ses) {
  const raw = deps?.sessionProvider?.();
  const cookie = typeof raw === "string" ? raw : "";
  const sig = cookie ? crypto.createHash("sha256").update(cookie).digest("hex") : "anon";
  if (sig === workerCookieSig) return;

  workerCookieSig = null;
  const myEpoch = workerEpoch;
  await ses.clearStorageData({ storages: ["cookies"] });
  if (cookie) {
    for (const { name, value } of parseCookieString(cookie)) {
      if (myEpoch !== workerEpoch) return;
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
      } catch {
        // ignora cookie recusado na partição de download
      }
    }
  }
  if (myEpoch === workerEpoch) workerCookieSig = sig;
}

function scheduleWorkerIdleClose() {
  if (idleTimer) clearTimeout(idleTimer);
  idleTimer = setTimeout(() => {
    idleTimer = null;
    if (!processing && workerWin && !workerWin.isDestroyed()) {
      workerWin.destroy();
      workerWin = null;
    }
  }, WORKER_IDLE_MS);
}

async function ensureWorkerWindow() {
  if (idleTimer) {
    clearTimeout(idleTimer);
    idleTimer = null;
  }
  if (workerWin && !workerWin.isDestroyed()) return workerWin;
  if (workerPromise) return workerPromise;

  workerPromise = (async () => {
    const myEpoch = workerEpoch;
    const ses = session.fromPartition(DL_PARTITION);
    if (!workerSessionReady) {
      workerSessionReady = true;
      ses.setUserAgent(deps.userAgent);
      ses.setPermissionRequestHandler((_wc, _p, cb) => cb(false));
      ses.setPermissionCheckHandler(() => false);
      ses.setDevicePermissionHandler(() => false);
      ses.on("will-download", (e) => e.preventDefault());

      ses.webRequest.onBeforeSendHeaders({ urls: ["https://*.googlevideo.com/videoplayback*"] }, (details, cb) => {
        const headers = { ...details.requestHeaders };
        // Nossos próprios pedidos GET em chunks levam X-YiMusic-Dl: removemos o cabeçalho e não re-interceptamos
        if (headers[INTERNAL_DL_HEADER] || headers[INTERNAL_DL_HEADER.toLowerCase()]) {
          delete headers[INTERNAL_DL_HEADER];
          delete headers[INTERNAL_DL_HEADER.toLowerCase()];
          cb({ cancel: false, requestHeaders: headers });
          return;
        }
        try {
          if (currentCapture) {
            const u = new URL(details.url);
            const mime = u.searchParams.get("mime") || "";
            const hasAuth = Boolean(
              u.searchParams.get("pot") || u.searchParams.get("sig") || u.searchParams.get("lsig") || u.searchParams.get("n")
            );
            if (mime.startsWith("audio/") && hasAuth) {
              currentCapture.candidates.push({
                url: details.url,
                itag: Number(u.searchParams.get("itag") || 0),
                clen: Number(u.searchParams.get("clen") || 0),
                dur: Number(u.searchParams.get("dur") || 0),
                mime
              });
              currentCapture.onCandidate?.();
            }
          }
        } catch {
          // ignora URL malformada
        }
        cb({ cancel: false, requestHeaders: headers });
      });
    }

    await syncWorkerCookies(ses);
    if (myEpoch !== workerEpoch) throw new Error("Extrator encerrado.");

    const w = new BrowserWindow({
      show: false,
      width: 900,
      height: 600,
      title: "YiMusic — Downloader",
      skipTaskbar: true,
      webPreferences: {
        session: ses,
        nodeIntegration: false,
        contextIsolation: true,
        sandbox: true,
        webSecurity: true,
        backgroundThrottling: false,
        autoplayPolicy: "no-user-gesture-required",
        spellcheck: false,
        devTools: false
      }
    });
    w.webContents.setUserAgent(deps.userAgent);
    w.webContents.setAudioMuted(true);

    const guard = (event, url) => {
      if (url !== "about:blank" && !isPlayerHost(url)) event.preventDefault();
    };
    w.webContents.on("will-navigate", guard);
    w.webContents.on("will-redirect", guard);
    w.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
    w.webContents.on("will-prevent-unload", (e) => e.preventDefault());
    w.on("closed", () => {
      if (workerWin === w) workerWin = null;
    });

    workerWin = w;
    return w;
  })().finally(() => {
    workerPromise = null;
  });

  return workerPromise;
}

function isAbortError(err) {
  return err?.name === "AbortError" || err?.code === "ERR_ABORTED" || err?.errno === -3 || /ERR_ABORTED|\(-3\)|aborted/i.test(String(err?.message));
}

// Captura a URL assinada (com PO Token) da faixa real, garantindo não confundir com pré-roll de anúncio
async function captureSignedStream(videoId, signal) {
  const w = await ensureWorkerWindow();
  await syncWorkerCookies(session.fromPartition(DL_PARTITION));
  if (signal.aborted) throw new DOMException("Cancelado", "AbortError");

  return new Promise((resolve, reject) => {
    let settled = false;
    let pollId = null;
    let timeoutId = null;
    let meta = null;

    const cleanup = () => {
      currentCapture = null;
      if (pollId) clearInterval(pollId);
      if (timeoutId) clearTimeout(timeoutId);
      signal.removeEventListener("abort", onAbort);
    };

    const finish = (err, val) => {
      if (settled) return;
      settled = true;
      cleanup();
      if (workerWin && !workerWin.isDestroyed()) {
        workerWin.loadURL("about:blank").catch(() => {});
      }
      if (err) reject(err);
      else resolve(val);
    };

    const onAbort = () => finish(new DOMException("Cancelado", "AbortError"));
    signal.addEventListener("abort", onAbort, { once: true });

    const tryMatch = () => {
      if (settled || !meta || !currentCapture) return;
      const list = currentCapture.candidates;
      if (!list.length) return;

      // Filtra apenas candidatos que batem com o contentLength (ou duração exata) da faixa pedida, nunca de anúncios!
      const valid = list.filter((c) => {
        if (meta.clens.length > 0 && c.clen > 0) {
          return meta.clens.includes(c.clen);
        }
        if (meta.lengthSeconds > 0 && c.dur > 0) {
          if (meta.lengthSeconds > 15 && c.dur <= 15) return false;
          return Math.abs(c.dur - meta.lengthSeconds) <= 2.5;
        }
        return false;
      });
      if (!valid.length) return;

      // Prioriza Opus 160 kbps (itag 251) > AAC 128 kbps (itag 140) > qualquer áudio maior
      valid.sort((a, b) => {
        const score = (x) => (x.itag === 251 ? 300 : x.itag === 140 ? 200 : 100) + (x.clen || 0) / 1e8;
        return score(b) - score(a);
      });
      const chosen = valid[0];
      finish(null, {
        url: chosen.url,
        clen: chosen.clen,
        mime: chosen.mime,
        ext: chosen.mime.includes("mp4") ? "m4a" : "webm",
        lkfs: meta.lkfs,
        preciseDuration: meta.preciseDuration || chosen.dur || meta.lengthSeconds || 0
      });
    };

    currentCapture = { id: videoId, candidates: [], onCandidate: tryMatch };

    timeoutId = setTimeout(() => {
      finish(new Error("Tempo esgotado ao obter o stream de áudio no YouTube Music."));
    }, CAPTURE_TIMEOUT_MS);

    pollId = setInterval(async () => {
      if (settled || !workerWin || workerWin.isDestroyed()) return;
      try {
        const info = await workerWin.webContents.executeJavaScript(`(() => {
          try {
            const skip = document.querySelector(".ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button");
            if (skip) skip.click();
            const mp = document.querySelector("#movie_player");
            if (!mp || typeof mp.getPlayerResponse !== "function") return null;
            const pr = mp.getPlayerResponse();
            const vid = pr?.videoDetails?.videoId || mp.getVideoData?.()?.video_id || "";
            if (vid !== "${videoId}") return null;
            const st = pr?.playabilityStatus?.status || "";
            if (st === "ERROR" || st === "UNPLAYABLE" || st === "LOGIN_REQUIRED") {
              return { unplayable: pr?.playabilityStatus?.reason || "Faixa indisponível para download." };
            }
            const ad = document.querySelector("#movie_player.ad-showing") !== null;
            const v = document.querySelector("video");
            if (v && v.paused && !ad) v.play().catch(() => {});
            const audioFmts = (pr?.streamingData?.adaptiveFormats || []).filter((f) => String(f.mimeType).startsWith("audio/"));
            const clens = audioFmts.map((f) => Number(f.contentLength || 0)).filter((n) => n > 0);
            const ms = audioFmts.map((f) => Number(f.approxDurationMs || 0)).filter((n) => n > 0);
            const a = pr?.playerConfig?.audioConfig || {};
            const lkfs = [a.trackAbsoluteLoudnessLkfs, a.perceptualLoudnessDb, Number.isFinite(a.loudnessDb) ? a.loudnessDb - 7 : NaN]
              .map(Number)
              .find((n) => Number.isFinite(n));
            return {
              clens,
              lengthSeconds: Number(pr?.videoDetails?.lengthSeconds || 0),
              preciseDuration: ms.length ? Math.min(...ms) / 1000 : 0,
              lkfs: Number.isFinite(lkfs) ? lkfs : null
            };
          } catch {
            return null;
          }
        })()`);
        if (settled || !info) return;
        if (info.unplayable) {
          finish(new Error(String(info.unplayable).slice(0, 160)));
          return;
        }
        meta = info;
        tryMatch();
      } catch {
        // página ainda navegando
      }
    }, 250);

    w.loadURL(WATCH_URL + videoId).catch((err) => {
      if (!isAbortError(err)) finish(new Error("Falha de rede ao abrir a faixa para download."));
    });
  });
}

function hasValidAudioHeader(buf) {
  if (!buf || buf.length < 12) return false;
  // WebM / Matroska EBML: 1A 45 DF A3
  if (buf[0] === 0x1a && buf[1] === 0x45 && buf[2] === 0xdf && buf[3] === 0xa3) return true;
  // MP4 / M4A ISO BMFF: ....ftyp
  if (buf.toString("latin1", 4, 8) === "ftyp") return true;
  return false;
}

async function downloadAudioChunks(streamInfo, job, signal) {
  ensureDirs();
  const ses = session.fromPartition(DL_PARTITION);
  const partPath = path.join(audioDir(), `${job.track.id}.part`);
  const finalPath = path.join(audioDir(), `${job.track.id}.${streamInfo.ext}`);
  const clen = streamInfo.clen > 0 ? streamInfo.clen : 0;
  if (clen > MAX_AUDIO_BYTES) throw new Error("Arquivo de áudio excede o limite de segurança (250 MB).");

  job.status = "downloading";
  job.expectedBytes = clen;
  job.receivedBytes = 0;
  job.progress = 0;
  emitState(true);

  const fh = await fs.promises.open(partPath, "w");
  let offset = 0;
  let checkedMagic = false;

  try {
    for (;;) {
      if (signal.aborted) throw new DOMException("Cancelado", "AbortError");
      if (clen > 0 && offset >= clen) break;

      const end = clen > 0 ? Math.min(offset + DL_CHUNK_BYTES - 1, clen - 1) : offset + DL_CHUNK_BYTES - 1;
      const cleanUrl = new URL(streamInfo.url);
      // "range" na query volta 403 neste URL assinado (WEB_REMIX + pot); o cabeçalho Range volta 206
      for (const k of ["ump", "sabr", "rn", "rbuf", "range"]) cleanUrl.searchParams.delete(k);

      let res = null;
      let lastErr = null;
      for (let attempt = 0; attempt < 3; attempt++) {
        try {
          res = await ses.fetch(cleanUrl.toString(), {
            method: "GET",
            headers: {
              Range: `bytes=${offset}-${end}`,
              [INTERNAL_DL_HEADER]: "1",
              // Sem Origin/Referer: com Origin o cabeçalho X-YiMusic-Dl vira preflight CORS e o pedido falha (net::ERR_FAILED)
              "User-Agent": deps.userAgent
            },
            signal
          });
          if (res.ok || res.status === 206) break;
          lastErr = new Error(`Servidor de mídia respondeu HTTP ${res.status}`);
        } catch (err) {
          if (isAbortError(err) && signal.aborted) throw err;
          lastErr = err;
        }
        await new Promise((r) => setTimeout(r, 400 * (attempt + 1)));
      }
      if (!res || (!res.ok && res.status !== 206)) {
        throw lastErr || new Error("Falha ao baixar segmento de áudio.");
      }

      const reader = res.body.getReader();
      let chunkGot = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (signal.aborted) {
          reader.cancel().catch(() => {});
          throw new DOMException("Cancelado", "AbortError");
        }
        const buf = Buffer.from(value.buffer, value.byteOffset, value.byteLength);
        if (!checkedMagic && offset === 0 && buf.length >= 12) {
          checkedMagic = true;
          if (!hasValidAudioHeader(buf)) {
            reader.cancel().catch(() => {});
            throw new Error("Formato de mídia inválido recebido.");
          }
        }
        if (offset + buf.length > MAX_AUDIO_BYTES) {
          reader.cancel().catch(() => {});
          throw new Error("Download excedeu o tamanho máximo permitido.");
        }
        await fh.write(buf);
        offset += buf.length;
        chunkGot += buf.length;
        job.receivedBytes = offset;
        if (clen > 0) job.progress = Math.min(0.99, offset / clen);
        emitState(false);
      }

      if (chunkGot === 0) break;
      if (clen === 0 && chunkGot < DL_CHUNK_BYTES) break;
    }

    if (offset < 8192 || (clen > 0 && offset !== clen)) {
      throw new Error("Download de áudio incompleto.");
    }
  } catch (err) {
    try { await fh.close(); } catch {}
    try { fs.rmSync(partPath, { force: true }); } catch {}
    throw err;
  }

  await fh.close();
  // Remove eventual arquivo antigo de outra extensão antes de renomear
  for (const ext of ["webm", "m4a"]) {
    const old = path.join(audioDir(), `${job.track.id}.${ext}`);
    if (old !== finalPath && fs.existsSync(old)) fs.rmSync(old, { force: true });
  }
  fs.renameSync(partPath, finalPath);
  return offset;
}

// Baixa e recodifica a capa em JPEG compacto (máx 512px) + extrai cores dominantes se faltarem
async function cacheCoverAndColors(track) {
  if (!isCoverUrl(track.cover)) return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };
  try {
    const res = await netFetch(track.cover, { signal: AbortSignal.timeout(8000), redirect: "error" });
    if (!res.ok) return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };
    const reader = res.body.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > MAX_COVER_BYTES) {
        reader.cancel().catch(() => {});
        return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };
      }
      chunks.push(value);
    }
    const buf = Buffer.concat(chunks);
    const dim = imageSize(buf);
    if (!dim || dim.width > 4096 || dim.height > 4096 || dim.width * dim.height > 16 * 1024 * 1024) {
      return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };
    }
    const img = nativeImage.createFromBuffer(buf);
    if (img.isEmpty()) return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };

    let color = track.color;
    let secondaryColor = track.secondaryColor;
    if (!color) {
      const tiny = img.resize({ width: 32, height: 32, quality: "good" });
      const extracted = dominantColors(tiny.toBitmap(), { bgra: true });
      color = extracted.color;
      secondaryColor = extracted.secondaryColor;
    }

    const side = Math.max(dim.width, dim.height);
    const outImg = side > 512 ? img.resize({ width: 512, height: 512, quality: "better" }) : img;
    const jpeg = outImg.toJPEG(86);
    writeAtomic(coverFilePath(track.id), jpeg);
    return { hasCover: true, color, secondaryColor };
  } catch {
    return { hasCover: false, color: track.color, secondaryColor: track.secondaryColor };
  }
}

async function cacheLyrics(track) {
  if (!deps?.ytmusic?.lyrics) return false;
  try {
    const res = await deps.ytmusic.lyrics({
      id: track.id,
      title: track.title,
      artist: track.artist,
      album: track.album,
      duration: track.duration
    });
    if (Array.isArray(res?.lines) && res.lines.length > 0) {
      writeAtomic(lyricsFilePath(track.id), JSON.stringify({ lines: res.lines, synced: Boolean(res.synced) }));
      return true;
    }
  } catch {
    // letra indisponível não impede o download do áudio
  }
  return false;
}

// ==========================================
// Fila serializada de downloads
// ==========================================
async function processQueue() {
  if (processing) return;
  processing = true;
  try {
    for (;;) {
      // Jobs em backoff de retry (#49) só voltam a rodar quando o prazo (retryAt) vence
      const job = queue.find((q) => q.status === "queued" && (!q.retryAt || q.retryAt <= Date.now()));
      if (!job) break;

      activeId = job.track.id;
      activeAbort = new AbortController();
      job.status = "preparing";
      job.progress = 0;
      job.error = "";
      emitState(true);

      try {
        // Inicia cache de capa e letra em paralelo enquanto captura o stream assinado
        const extrasPromise = Promise.all([cacheCoverAndColors(job.track), cacheLyrics(job.track)]);
        const streamInfo = await captureSignedStream(job.track.id, activeAbort.signal);
        const bytes = await downloadAudioChunks(streamInfo, job, activeAbort.signal);
        const [coverRes, hasLyrics] = await extrasPromise;

        const entry = {
          id: job.track.id,
          title: job.track.title,
          artist: job.track.artist,
          artists: job.track.artists || [],
          album: job.track.album || "",
          duration: job.track.duration || Math.round(streamInfo.preciseDuration || 0),
          preciseDuration: streamInfo.preciseDuration || job.track.duration || 0,
          lkfs: streamInfo.lkfs,
          mimeType: streamInfo.mime,
          ext: streamInfo.ext,
          bytes,
          hasCover: coverRes.hasCover,
          hasLyrics,
          color: coverRes.color || "",
          secondaryColor: coverRes.secondaryColor || "",
          remoteCover: job.track.cover || "",
          downloadedAt: Date.now()
        };

        entries.set(entry.id, entry);
        // Cota reavaliada onde os bytes commitam, não só no enqueue (auditoria run-1,
        // downloads.quota.enqueue-only-enforcement). activeId ainda cobre o track recém-concluído
        // (o finally que limpa activeId roda depois), então ele está protegido da evicção.
        applyQuota();
        saveIndex();
        queue = queue.filter((q) => q.track.id !== entry.id);
        emitState(true);
      } catch (err) {
        if (isAbortError(err) && activeAbort.signal.aborted) {
          queue = queue.filter((q) => q.track.id !== job.track.id);
          emitState(true);
        } else {
          // #49: erro de job vira retry automático com backoff antes do erro final
          markJobError(job, err);
        }
      } finally {
        activeId = "";
        activeAbort = null;
      }
    }
  } finally {
    processing = false;
    scheduleWorkerIdleClose();
    // Job(s) em backoff de retry: acorda o processQueue no prazo do mais próximo
    scheduleRetryRun();
  }
}

// #49: marca o erro do job. Com tentativas restantes, volta para a fila em backoff
// (retryAt = agora + atraso) e a UI mostra "tentando de novo"; esgotadas, erro final.
function markJobError(job, err) {
  const message = String(err?.message || "Não foi possível baixar esta faixa.").slice(0, 160);
  const attempts = (job.attempts || 0) + 1;
  const delay = RETRY_DELAYS_MS[attempts - 1];
  if (delay) {
    job.attempts = attempts;
    job.status = "queued";
    job.retrying = true;
    job.retryAttempt = attempts;
    job.retryTotal = RETRY_DELAYS_MS.length;
    job.retryAt = Date.now() + delay;
    job.error = message;
    emitState(true);
  } else {
    job.status = "error";
    job.retrying = false;
    job.retryAt = 0;
    job.error = message;
    deps?.onError?.(new Error(`Download falhou (${job.track.id}): ${message}`));
    emitState(true);
  }
}

// #49: se há job em backoff, (re)agenda o processQueue para o prazo mais próximo
function scheduleRetryRun() {
  if (retryTimer) {
    clearTimeout(retryTimer);
    retryTimer = null;
  }
  const pending = queue.find((q) => q.status === "queued" && q.retryAt && q.retryAt > Date.now());
  if (!pending) return;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    processQueue();
  }, Math.max(50, pending.retryAt - Date.now()));
}

function enqueue(rawTracks) {
  const list = Array.isArray(rawTracks) ? rawTracks : [rawTracks];
  let added = 0;
  let skipped = 0;

  // #53: cota de espaço — se o total em disco passou da cota, remove as faixas mais antigas
  // por downloadedAt até caber. Nunca remove a faixa tocando offline agora nem as em fila.
  applyQuota();

  for (const raw of list.slice(0, 200)) {
    const track = sanitizeDownloadTrack(raw);
    if (!track) continue;
    if (hasOfflineAudio(track.id)) {
      skipped += 1;
      continue;
    }
    const existing = queue.find((q) => q.track.id === track.id);
    if (existing) {
      if (existing.status === "error") {
        existing.status = "queued";
        existing.error = "";
        existing.progress = 0;
        existing.receivedBytes = 0;
        // #49: retry manual (botão "Tentar novamente") recomeça a contagem das tentativas automáticas
        existing.attempts = 0;
        existing.retrying = false;
        existing.retryAt = 0;
        existing.retryAttempt = 0;
        added += 1;
      } else {
        skipped += 1;
      }
      continue;
    }
    queue.push({
      track,
      status: "queued",
      progress: 0,
      receivedBytes: 0,
      expectedBytes: 0,
      error: ""
    });
    added += 1;
  }

  if (added > 0) {
    emitState(true);
    processQueue();
  }
  return { added, skipped, state: getState() };
}

// #53: aplica a cota de espaço — se o total em disco passou da cota, remove as faixas
// mais antigas por downloadedAt (via planQuotaEviction) até caber. Nunca remove a faixa
// tocando offline agora (player.nowPlayingId) nem as em fila de download ativa.
function applyQuota() {
  if (quotaBytes <= 0 || entries.size === 0) return;
  const playingId = typeof deps?.nowPlayingId === "function" ? deps.nowPlayingId() : "";
  const protectedIds = [playingId, activeId].filter(Boolean);
  const removeIds = planQuotaEviction({
    tracks: Array.from(entries.values()),
    quotaBytes,
    protectedIds
  });
  if (!removeIds.length) return;
  for (const id of removeIds) {
    entries.delete(id);
    try {
      deleteTrackFiles(id);
    } catch (err) {
      deps?.onError?.(new Error(`Falha ao apagar arquivos de ${id} (cota): ${err?.message}`));
    }
  }
  saveIndex();
}

// #53: define a cota em GB (0 = ilimitado). Valor validado; o toggle visual entra na Fase 11.
function setQuotaGB(value) {
  const n = Number(value);
  if (!Number.isFinite(n) || n < 0) return false;
  quotaGB = Math.min(1024, Math.floor(n));
  quotaBytes = quotaGB * GB_BYTES;
  return true;
}

function cancel(videoId) {
  if (videoId === "all") {
    queue = queue.filter((q) => q.track.id === activeId);
    if (activeAbort) activeAbort.abort();
    else queue = [];
    emitState(true);
    return { state: getState() };
  }
  if (!isVideoId(videoId)) throw Object.assign(new Error("Parâmetro inválido."), { invalidInput: true });
  if (activeId === videoId && activeAbort) {
    activeAbort.abort();
  } else {
    queue = queue.filter((q) => q.track.id !== videoId);
    emitState(true);
  }
  return { state: getState() };
}

function deleteTrackFiles(id) {
  for (const ext of ["webm", "m4a", "part"]) {
    const p = path.join(audioDir(), `${id}.${ext}`);
    if (fs.existsSync(p)) fs.rmSync(p, { force: true });
  }
  const c = coverFilePath(id);
  if (c && fs.existsSync(c)) fs.rmSync(c, { force: true });
  const l = lyricsFilePath(id);
  if (l && fs.existsSync(l)) fs.rmSync(l, { force: true });
}

function remove(videoId) {
  if (!isVideoId(videoId)) throw Object.assign(new Error("Parâmetro inválido."), { invalidInput: true });
  if (activeId === videoId && activeAbort) activeAbort.abort();
  queue = queue.filter((q) => q.track.id !== videoId);
  entries.delete(videoId);
  try {
    deleteTrackFiles(videoId);
  } catch (err) {
    deps?.onError?.(new Error(`Falha ao apagar arquivos de ${videoId}: ${err?.message}`));
  }
  saveIndex();
  emitState(true);
  return { state: getState() };
}

function clearAll() {
  queue = [];
  if (activeAbort) activeAbort.abort();
  for (const id of entries.keys()) {
    try { deleteTrackFiles(id); } catch {}
  }
  entries.clear();
  saveIndex();
  emitState(true);
  return { state: getState() };
}

// Chamado em logout e before-quit: para downloads ativos e limpa a partição em memória
async function stopWorker({ wipeSession = false } = {}) {
  workerEpoch += 1;
  if (idleTimer) {
    clearTimeout(idleTimer);
    idleTimer = null;
  }
  if (retryTimer) {
    clearTimeout(retryTimer); // #49: sem fila, não há retry para acordar
    retryTimer = null;
  }
  queue = [];
  if (activeAbort) activeAbort.abort();
  if (workerWin && !workerWin.isDestroyed()) workerWin.destroy();
  workerWin = null;
  if (!wipeSession) return true;
  try {
    const ses = session.fromPartition(DL_PARTITION);
    await ses.clearStorageData();
    await ses.clearCache();
    await ses.clearAuthCache();
    workerCookieSig = null;
    return true;
  } catch {
    workerCookieSig = null;
    return false;
  }
}

// Chamado em panicPurge: destrói worker, partição e todos os downloads em disco
async function wipeAll() {
  await stopWorker({ wipeSession: true });
  entries.clear();
  try {
    const dir = baseDir();
    if (fs.existsSync(dir)) fs.rmSync(dir, { recursive: true, force: true });
    return true;
  } catch {
    return false;
  }
}

// #16 (Fase 4): exporta a letra da faixa (.lrc sincronizada ou .txt) para um arquivo escolhido
// pelo usuário. Lê do cache em disco; sem cache, busca pelo mesmo caminho do ytm:lyrics e grava.
// O ajuste manual da sincronia (offset, em segundos) é aplicado nos carimbos na serialização.
async function exportLyrics({ videoId, title, artist, offset = 0 } = {}) {
  if (!isVideoId(videoId)) throw Object.assign(new Error("Parâmetro inválido."), { invalidInput: true });
  const shift = Number.isFinite(offset) ? Math.max(-10, Math.min(10, offset)) : 0;

  // 1) letra do cache em disco; 2) sem cache: busca (mesmo caminho do ytm:lyrics) e grava
  let data = getLyrics(videoId);
  if (!data) {
    const ok = await cacheLyrics({
      id: videoId,
      title: String(title || "").slice(0, 200),
      artist: String(artist || "").slice(0, 200),
      album: "",
      duration: 0
    });
    data = ok ? getLyrics(videoId) : null;
  }
  if (!data || !Array.isArray(data.lines) || data.lines.length === 0) {
    return { exported: false, error: "Nenhuma letra disponível para esta faixa." };
  }

  const safeName = (String(title || "").replace(/[\\/:*?"<>|]/g, " ").trim() || videoId).slice(0, 80);
  const ext = data.synced ? "lrc" : "txt";
  const content = data.synced
    ? serializeLrc(data.lines, { title: String(title || ""), artist: String(artist || ""), offset: shift })
    : data.lines.map((l) => String(l?.text || "").replace(/\s*[\r\n]+\s*/g, " ").trim()).join("\r\n") + "\r\n";

  const win = deps?.getMainWindow?.();
  const options = {
    title: "Exportar letra",
    defaultPath: `${safeName}.${ext}`,
    filters: [
      { name: data.synced ? "Letra sincronizada (LRC)" : "Texto (TXT)", extensions: [ext] },
      { name: "Todos os arquivos", extensions: ["*"] }
    ]
  };
  const result = win && !win.isDestroyed() ? await dialog.showSaveDialog(win, options) : await dialog.showSaveDialog(options);
  if (result.canceled || !result.filePath) {
    return { exported: false, canceled: true };
  }
  // Garante a extensão escolhida mesmo se o usuário digitar o nome sem ela
  const target = result.filePath.toLowerCase().endsWith(`.${ext}`) ? result.filePath : `${result.filePath}.${ext}`;
  fs.writeFileSync(target, content, "utf8");
  return { exported: true, format: ext, path: target };
}

module.exports = {
  registerScheme,
  init,
  getState,
  enqueue,
  cancel,
  remove,
  clearAll,
  getLyrics,
  hasOfflineAudio,
  getOfflinePlayerUrl,
  handleCoverRequest,
  handlePlayerMediaRequest,
  exportLyrics,
  setQuotaGB,
  stopWorker,
  wipeAll
};
// [FEATURE:DOWNLOADS] FIM

