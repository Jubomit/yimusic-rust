// Cliente do YouTube Music (Innertube) — executa SOMENTE no processo principal.
// Entrega ao renderer apenas dados públicos já normalizados (faixas, playlists, letras)
// e URLs de um proxy de streaming local; cookies/tokens nunca saem daqui.
const http = require("http");
const crypto = require("crypto");
const { Readable } = require("stream");

let yt = null; // Innertube em cache
let ytKey = null; // identifica a sessão usada para criar o cliente
let ytPromise = null;
let getSession = () => null;
let platformReady = false;

// Proxy de streaming
let proxyServer = null;
let proxyBase = "";
const proxyToken = crypto.randomBytes(16).toString("hex");
const streamCache = new Map(); // videoId -> { url, size, mime, expires }

function init({ sessionProvider }) {
  getSession = sessionProvider;
}

// ==========================================
// Cliente Innertube
// ==========================================
function setupPlatform(Platform) {
  if (platformReady) return;
  // O youtubei.js exige um avaliador de JS para decifrar as URLs de áudio
  Platform.shim.eval = async (data, env) =>
    new Function(
      `${data.output}\nreturn process(${JSON.stringify(env.n ?? "")},${JSON.stringify(env.sp ?? "")},${JSON.stringify(env.sig ?? "")});`
    )();
  platformReady = true;
}

// Só sessões por cookie são aceitas pelo YouTube Music (WEB_REMIX).
// O token OAuth do Device Code só funciona no cliente TV do YouTube: o browse do YT Music responde 400.
function cookieSession() {
  const session = getSession();
  return typeof session === "string" && session ? session : null;
}

function sessionKey(session) {
  return session ? `c:${session.length}:${session.slice(-24)}` : "anon";
}

async function getClient() {
  const session = cookieSession();
  const key = sessionKey(session);
  if (yt && ytKey === key) return yt;
  if (ytPromise && ytKey === key) return ytPromise;

  ytKey = key;
  ytPromise = (async () => {
    const { Innertube, UniversalCache, Platform } = require("youtubei.js");
    setupPlatform(Platform);
    const opts = { cache: new UniversalCache(false), lang: "pt", location: "BR" };
    const client = await Innertube.create({ ...opts, cookie: session || undefined });
    yt = client;
    return client;
  })();

  try {
    return await ytPromise;
  } catch (err) {
    yt = null;
    ytKey = null;
    throw err;
  } finally {
    ytPromise = null;
  }
}

// Dados pessoais (biblioteca, curtidas) exigem sessão por cookie
function requirePersonal() {
  if (!cookieSession()) {
    const err = new Error(
      "Biblioteca e curtidas da conta exigem entrar pela janela do Google (login com cookies). O login por código só libera busca, reprodução e playlists públicas."
    );
    err.needsCookie = true;
    throw err;
  }
}

// ==========================================
// Normalização
// ==========================================
const txt = (v) => (typeof v === "string" ? v : v?.text || "");

function pickThumb(item) {
  const list =
    item?.thumbnails ||
    item?.thumbnail?.contents ||
    (Array.isArray(item?.thumbnail) ? item.thumbnail : null) ||
    item?.thumbnail?.thumbnails ||
    [];
  const url = list[list.length - 1]?.url || "";
  // Miniaturas do Google aceitam tamanho no sufixo (=w120-h120-...)
  return url.replace(/=w\d+-h\d+[^/]*$/, "=w544-h544-l90-rj").replace(/^\/\//, "https://");
}

function colorFromId(id) {
  const hue = parseInt(crypto.createHash("md5").update(String(id)).digest("hex").slice(0, 4), 16) % 360;
  return [`hsl(${hue}, 85%, 55%)`, `hsl(${(hue + 40) % 360}, 75%, 45%)`];
}

function toTrack(item, fallback = {}) {
  const id = item?.id || item?.video_id || item?.endpoint?.payload?.videoId;
  if (!id || typeof id !== "string" || id.length !== 11) return null;
  const artistList = item.artists || item.authors || (item.author ? [item.author] : []);
  const artist =
    artistList.map((a) => a?.name || txt(a)).filter(Boolean).join(", ") || fallback.artist || "Artista desconhecido";
  const [color, secondaryColor] = colorFromId(id);
  return {
    id,
    title: txt(item.title) || fallback.title || "Sem título",
    artist,
    album: txt(item.album?.name) || fallback.album || "",
    duration: item.duration?.seconds || (typeof item.duration === "number" ? item.duration : 0),
    audioUrl: streamUrlFor(id),
    cover: pickThumb(item) || fallback.cover || `https://i.ytimg.com/vi/${id}/hqdefault.jpg`,
    color,
    secondaryColor,
    genre: "",
    plays: "",
    lyrics: []
  };
}

function toPlaylistCard(item) {
  const rawId = item?.id || item?.endpoint?.payload?.browseId;
  if (!rawId) return null;
  const type = item.item_type;
  if (type && type !== "playlist" && type !== "album") return null;
  return {
    id: String(rawId).replace(/^VL/, ""),
    kind: type === "album" ? "album" : "playlist",
    browseId: String(rawId),
    title: txt(item.title) || "Playlist",
    subtitle: txt(item.subtitle) || "",
    cover: pickThumb(item)
  };
}

function dedupeTracks(list) {
  const seen = new Set();
  return list.filter((t) => t && !seen.has(t.id) && seen.add(t.id));
}

// ==========================================
// Consultas
// ==========================================
async function search(query) {
  const q = String(query || "").trim().slice(0, 200);
  if (!q) return { tracks: [], playlists: [] };
  const client = await getClient();
  const [songs, playlists] = await Promise.all([
    client.music.search(q, { type: "song" }).catch(() => null),
    client.music.search(q, { type: "playlist" }).catch(() => null)
  ]);
  const songItems = songs?.songs?.contents || songs?.contents?.[0]?.contents || [];
  const plItems = playlists?.contents?.[0]?.contents || [];
  return {
    tracks: dedupeTracks(songItems.map((i) => toTrack(i))),
    playlists: plItems.map(toPlaylistCard).filter(Boolean)
  };
}

async function home() {
  const client = await getClient();
  const feed = await client.music.getHomeFeed();
  const sections = [];
  for (const section of feed.sections || []) {
    const title = txt(section.header?.title);
    const items = section.contents || [];
    const tracks = dedupeTracks(items.map((i) => (i.item_type === "song" || i.item_type === "video" || i.video_id ? toTrack(i) : null)));
    const playlists = items.map(toPlaylistCard).filter(Boolean);
    if (title && (tracks.length || playlists.length)) sections.push({ title, tracks, playlists });
  }
  return { sections };
}

function playlistHeader(pl) {
  const h = pl?.header;
  return {
    name: txt(h?.title) || "Playlist",
    description: txt(h?.description) || txt(h?.subtitle) || "",
    cover: pickThumb(h) || ""
  };
}

async function playlist(id) {
  const pid = String(id || "").replace(/^VL/, "");
  if (!/^[\w-]{2,64}$/.test(pid)) throw new Error("Playlist inválida.");
  const client = await getClient();
  const pl = await client.music.getPlaylist(pid);
  const header = playlistHeader(pl);
  const tracks = dedupeTracks((pl.items || pl.contents || []).map((i) => toTrack(i, { cover: header.cover })));
  return { id: pid, ...header, tracks };
}

// Álbum: o Innertube devolve outra estrutura (contents = faixas)
async function album(browseId) {
  const client = await getClient();
  const al = await client.music.getAlbum(String(browseId));
  const header = playlistHeader(al);
  const tracks = dedupeTracks((al.contents || []).map((i) => toTrack(i, { cover: header.cover, album: header.name })));
  return { id: String(browseId), ...header, tracks };
}

async function likedSongs() {
  requirePersonal();
  return playlist("LM");
}

async function library() {
  requirePersonal();
  const client = await getClient();
  const lib = await client.music.getLibrary();
  const items = lib.playlists || lib.contents || [];
  return { playlists: items.map(toPlaylistCard).filter(Boolean) };
}

async function setLike({ id, like }) {
  if (!/^[\w-]{11}$/.test(String(id))) throw new Error("Faixa inválida.");
  requirePersonal();
  const client = await getClient();
  if (like) await client.interact.like(String(id));
  else await client.interact.removeRating(String(id));
  return { id, liked: !!like };
}

async function related(videoId) {
  if (!/^[\w-]{11}$/.test(String(videoId))) return { tracks: [] };
  const client = await getClient();
  const up = await client.music.getUpNext(String(videoId));
  return { tracks: dedupeTracks((up.contents || []).map((i) => toTrack(i))) };
}

// Letras: tenta sincronizada (LRCLIB), cai para texto simples do YouTube Music
function parseLrc(lrc) {
  const lines = [];
  for (const raw of String(lrc || "").split(/\r?\n/)) {
    const m = raw.match(/^\[(\d+):(\d+(?:\.\d+)?)\](.*)$/);
    if (m) lines.push({ time: Math.round(Number(m[1]) * 60 + Number(m[2])), text: m[3].trim() || "♪" });
  }
  return lines;
}

async function lyrics({ id, title, artist, duration }) {
  try {
    const url = new URL("https://lrclib.net/api/get");
    url.searchParams.set("track_name", String(title || "").slice(0, 200));
    url.searchParams.set("artist_name", String(artist || "").split(",")[0].slice(0, 200));
    if (duration) url.searchParams.set("duration", String(Math.round(duration)));
    const res = await fetch(url, { signal: AbortSignal.timeout(8000), headers: { "User-Agent": "YiMusic/1.0" } });
    if (res.ok) {
      const data = await res.json();
      const synced = parseLrc(data.syncedLyrics);
      if (synced.length) return { synced: true, lines: synced };
      if (data.plainLyrics) {
        return { synced: false, lines: String(data.plainLyrics).split(/\r?\n/).map((text, i) => ({ time: i, text })) };
      }
    }
  } catch {
    // segue para o fallback
  }
  try {
    if (/^[\w-]{11}$/.test(String(id))) {
      const client = await getClient();
      const ly = await client.music.getLyrics(String(id));
      const text = txt(ly?.description);
      if (text) return { synced: false, lines: text.split(/\r?\n/).map((t, i) => ({ time: i, text: t })) };
    }
  } catch {
    // sem letra
  }
  return { synced: false, lines: [] };
}

// ==========================================
// Proxy de streaming (127.0.0.1)
// ==========================================
function streamUrlFor(videoId) {
  return proxyBase ? `${proxyBase}/${proxyToken}/${videoId}` : "";
}

async function resolveStream(videoId) {
  const cached = streamCache.get(videoId);
  if (cached && cached.expires > Date.now()) return cached;

  const client = await getClient();
  const info = await client.music.getInfo(videoId);
  // WebM/Opus toca direto no <audio>; o MP4 do YouTube é DASH fragmentado e exigiria MSE
  let fmt;
  try {
    fmt = info.chooseFormat({ type: "audio", quality: "best", format: "webm" });
  } catch {
    fmt = info.chooseFormat({ type: "audio", quality: "best" });
  }
  const url = await fmt.decipher(client.session.player);
  const entry = {
    url,
    size: Number(fmt.content_length) || 0,
    mime: (fmt.mime_type || "audio/mp4").split(";")[0],
    expires: Date.now() + 30 * 60 * 1000
  };
  streamCache.set(videoId, entry);
  if (streamCache.size > 50) streamCache.delete(streamCache.keys().next().value);
  return entry;
}

async function handleStream(req, res) {
  const m = req.url.match(/^\/([0-9a-f]{32})\/([\w-]{11})(?:\?.*)?$/);
  const cors = {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Headers": "Range",
    "Access-Control-Expose-Headers": "Content-Range, Accept-Ranges, Content-Length"
  };
  if (req.method === "OPTIONS") {
    res.writeHead(204, cors).end();
    return;
  }
  if (!m || m[1] !== proxyToken || (req.method !== "GET" && req.method !== "HEAD")) {
    res.writeHead(403, cors).end();
    return;
  }

  const videoId = m[2];
  const controller = new AbortController();
  res.on("close", () => controller.abort());

  try {
    let stream = await resolveStream(videoId);
    const headers = {};
    if (req.headers.range) headers.Range = req.headers.range;
    let upstream = await fetch(stream.url, { headers, signal: controller.signal });
    if (upstream.status === 403 || upstream.status === 410) {
      // URL expirou: renova uma vez
      streamCache.delete(videoId);
      stream = await resolveStream(videoId);
      upstream = await fetch(stream.url, { headers, signal: controller.signal });
    }
    const out = { ...cors, "Content-Type": stream.mime, "Accept-Ranges": "bytes" };
    for (const h of ["content-length", "content-range"]) {
      const v = upstream.headers.get(h);
      if (v) out[h] = v;
    }
    res.writeHead(upstream.status, out);
    if (req.method === "HEAD" || !upstream.body) {
      res.end();
      return;
    }
    Readable.fromWeb(upstream.body).on("error", () => res.destroy()).pipe(res);
  } catch (err) {
    if (controller.signal.aborted) return;
    console.warn("[YTM] Falha no stream:", err?.message);
    if (!res.headersSent) res.writeHead(502, cors);
    res.end();
  }
}

function startProxy() {
  if (proxyServer) return Promise.resolve(proxyBase);
  return new Promise((resolve, reject) => {
    proxyServer = http.createServer((req, res) => {
      handleStream(req, res).catch(() => res.destroy());
    });
    proxyServer.once("error", reject);
    proxyServer.listen(0, "127.0.0.1", () => {
      proxyBase = `http://127.0.0.1:${proxyServer.address().port}`;
      resolve(proxyBase);
    });
  });
}

function stopProxy() {
  if (proxyServer) proxyServer.close();
  proxyServer = null;
}

module.exports = {
  init,
  startProxy,
  stopProxy,
  search,
  home,
  playlist,
  album,
  likedSongs,
  library,
  related,
  setLike,
  lyrics
};
