// Cliente do YouTube Music (Innertube) — executa SOMENTE no processo principal.
// Entrega ao renderer apenas dados públicos já normalizados (faixas, playlists, letras).
// A reprodução fica em electron/player.cjs (janela oculta do YouTube Music); cookies/tokens nunca saem daqui.
const crypto = require("crypto");
const { cleanTitle, primaryArtist, pickLyricsResult, parseLrc } = require("./lyrics-utils.cjs");
const { stripVl, dedupeCards } = require("./playlist-utils.cjs");
const { vaultLoadFailed } = require("./vault.cjs");

let yt = null; // Innertube em cache
let ytKey = null; // identifica a sessão usada para criar o cliente
let ytPromise = null;
let getSession = () => null;
let externalLyricsAllowed = () => true;
let platformReady = false;

function init({ sessionProvider, allowExternalLyrics }) {
  getSession = sessionProvider;
  if (typeof allowExternalLyrics === "function") externalLyricsAllowed = allowExternalLyrics;
}

// ==========================================
// Cliente Innertube
// ==========================================
function setupPlatform(Platform, Parser) {
  if (platformReady) return;
  // O handler padrão do parser lê `package.json#bugs.url`, campo que o electron-builder remove das
  // dependências empacotadas: um nó que o youtubei.js não entende (o parser só avisaria e o ignoraria)
  // virava TypeError e derrubava a página inteira (ex.: a Home). Aqui só registra classe e tipo do erro.
  Parser.setParserErrorHandler(({ classname, error_type, error }) => {
    console.warn(`[YTM] parser: ${error_type} em ${classname}${error?.message ? `: ${error.message}` : ""}`);
  });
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

// Hash da sessão inteira (length + final do cookie colidia entre logins diferentes)
function sessionKey(session) {
  return session ? `c:${crypto.createHash("sha256").update(session).digest("hex")}` : "anon";
}

async function getClient() {
  const session = cookieSession();
  const key = sessionKey(session);
  if (yt && ytKey === key) return yt;
  if (ytPromise && ytKey === key) return ytPromise;

  ytKey = key;
  yt = null;
  const promise = (async () => {
    const { Innertube, UniversalCache, Platform, Parser } = require("youtubei.js");
    setupPlatform(Platform, Parser);
    // retrieve_player: false → não baixa nem analisa o player.js (~200 ms travando o processo main, e com ele
    // os comandos de pausa/volume). A reprodução é do player oculto: nada aqui decifra URL de áudio.
    const opts = { cache: new UniversalCache(false), lang: "pt", location: "BR", retrieve_player: false };
    return Innertube.create({ ...opts, cookie: session || undefined });
  })();
  ytPromise = promise;

  // Uma criação antiga (sessão trocada no meio) só grava o cache se ainda for a vigente
  try {
    const client = await promise;
    if (ytPromise === promise) yt = client;
    return client;
  } catch (err) {
    if (ytPromise === promise) {
      yt = null;
      ytKey = null;
    }
    throw err;
  } finally {
    if (ytPromise === promise) ytPromise = null;
  }
}

// Logout/pânico: esquece o cliente (e os cookies que ele guarda em memória)
function reset() {
  yt = null;
  ytKey = null;
  ytPromise = null;
  lyricsCache.clear();
}

// Dados pessoais (biblioteca, curtidas) exigem sessão por cookie
function requirePersonal() {
  if (!cookieSession()) {
    // Cofre que existe mas não abriu agora (disco ocupado, arquivo travado): não mandar o usuário logar de novo
    if (vaultLoadFailed()) throw new Error("Não foi possível abrir a sessão salva agora. Tente de novo em instantes.");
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

// "3:45" ou "1:02:03" → segundos (0 se não for um relógio)
function parseClock(s) {
  if (typeof s !== "string" || !/^\d+(:\d{1,2}){1,2}$/.test(s.trim())) return 0;
  return s.trim().split(":").reduce((acc, n) => acc * 60 + Number(n), 0);
}

function toTrack(item, fallback = {}) {
  const id = item?.id || item?.video_id || item?.endpoint?.payload?.videoId;
  if (!id || typeof id !== "string" || id.length !== 11) return null;
  // `[]` é truthy: escolhe a primeira lista que de fato tem nomes
  const nonEmpty = (l) => (Array.isArray(l) && l.length ? l : null);
  const artistList = nonEmpty(item.artists) || nonEmpty(item.authors) || (item.author ? [item.author] : []);
  const artist =
    artistList.map((a) => a?.name || txt(a)).filter(Boolean).join(", ") || fallback.artist || "Artista desconhecido";
  const [color, secondaryColor] = colorFromId(id);
  return {
    id,
    title: txt(item.title) || fallback.title || "Sem título",
    artist,
    album: txt(item.album?.name) || fallback.album || "",
    duration:
      item.duration?.seconds ||
      (typeof item.duration === "number" ? item.duration : 0) ||
      parseClock(txt(item.duration?.text) || txt(item.fixed_columns?.[0]?.title)),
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
    id: stripVl(rawId),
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
  const failures = [];
  const settle = (p) =>
    p.catch((err) => {
      failures.push(err);
      return null;
    });
  const [songs, playlists] = await Promise.all([
    settle(client.music.search(q, { type: "song" })),
    settle(client.music.search(q, { type: "playlist" }))
  ]);
  // As duas falharam: propaga (offline/sessão revogada) em vez de fingir "sem resultados"
  if (failures.length === 2) throw failures[0];
  const songItems = songs?.songs?.contents || songs?.contents?.[0]?.contents || [];
  const plItems = playlists?.contents?.[0]?.contents || [];
  return {
    tracks: dedupeTracks(songItems.map((i) => toTrack(i))),
    playlists: dedupeCards(plItems.map(toPlaylistCard))
  };
}

// A 1ª página da Início traz só ~3 seções e o YouTube muda quais (os recomendados vêm no fim):
// segue as continuações até o feed acabar (~4 páginas, ~13 seções); 8 é só o teto
const HOME_MAX_PAGES = 8;

async function home() {
  const client = await getClient();
  let feed = await client.music.getHomeFeed();
  const raw = [...(feed.sections || [])];
  // Falha numa continuação devolve o que já foi lido
  for (let page = 0; feed.has_continuation && page < HOME_MAX_PAGES; page++) {
    try {
      feed = await feed.getContinuation();
    } catch (err) {
      console.warn("[YTM] Continuação da Início falhou:", err?.message);
      break;
    }
    raw.push(...(feed.sections || []));
  }
  const sections = [];
  for (const section of raw) {
    const title = txt(section.header?.title);
    const items = section.contents || [];
    const tracks = dedupeTracks(items.map((i) => (i.item_type === "song" || i.item_type === "video" || i.video_id ? toTrack(i) : null)));
    const playlists = dedupeCards(items.map(toPlaylistCard));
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

// Curtidas e playlists grandes: as linhas fora da tela não renderizam (content-visibility), o teto é a rede
const PLAYLIST_MAX_TRACKS = 1500;
const PLAYLIST_MAX_PAGES = 16;
const LIBRARY_MAX_PAGES = 10;

// Segue as continuações da playlist (cada página traz ~100 faixas)
async function playlist(id) {
  const pid = String(id || "").replace(/^VL/, "");
  if (!/^[\w-]{2,64}$/.test(pid)) throw new Error("Playlist inválida.");
  const client = await getClient();
  let pl = await client.music.getPlaylist(pid);
  const header = playlistHeader(pl);
  let tracks = dedupeTracks((pl.items || []).map((i) => toTrack(i, { cover: header.cover })));
  // Teto de páginas + tolerância: falha numa continuação devolve o que já foi lido
  for (let page = 0; pl.has_continuation && tracks.length < PLAYLIST_MAX_TRACKS && page < PLAYLIST_MAX_PAGES; page++) {
    try {
      pl = await pl.getContinuation();
    } catch (err) {
      console.warn("[YTM] Continuação da playlist falhou:", err?.message);
      break;
    }
    tracks = dedupeTracks([...tracks, ...(pl.items || []).map((i) => toTrack(i, { cover: header.cover }))]);
  }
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

// A biblioteca vem como seções (Grid/MusicShelf); os cards ficam em grid.items / shelf.contents
// Segue as continuações (antes só a 1ª página: bibliotecas grandes ficavam incompletas)
async function libraryPlaylists(client) {
  let page = await client.music.getLibrary();
  const flat = (sections) => (sections || []).flatMap((section) => section?.items || section?.contents || []);
  let items = flat(page.contents);
  for (let n = 0; page.has_continuation && n < LIBRARY_MAX_PAGES; n++) {
    try {
      page = await page.getContinuation();
    } catch (err) {
      console.warn("[YTM] Continuação da biblioteca falhou:", err?.message);
      break;
    }
    const c = page.contents;
    items = items.concat(c?.items || c?.contents || []);
  }
  return dedupeCards(items.map(toPlaylistCard));
}

async function library() {
  requirePersonal();
  const client = await getClient();
  return { playlists: await libraryPlaylists(client) };
}

async function setLike({ id, like }) {
  if (!/^[\w-]{11}$/.test(String(id))) throw new Error("Faixa inválida.");
  requirePersonal();
  const client = await getClient();
  if (like) await client.interact.like(String(id));
  else await client.interact.removeRating(String(id));
  return { id, liked: !!like };
}

// Com DEDUPE_OPTION_CHECK, duplicata volta como STATUS_FAILED sem playlistEditResults (sem diálogo; medido em 2026-10-17),
// igual a outras falhas. Confirma lendo a playlist. Não procurar texto na resposta: o sucesso traz "confirmDialogRenderer"
// na lista de renderers de frameworkUpdates
async function isInPlaylist(pid, videoId) {
  try {
    const { tracks } = await playlist(pid);
    return tracks.some((t) => t.id === videoId);
  } catch {
    return false;
  }
}

async function addToPlaylist({ playlistId, videoId, force = false }) {
  // Só playlists criadas por usuário (PL...): álbuns (MPRE/OLAK), mixes (RD), curtidas (LM) e afins não aceitam faixas
  const pid = String(playlistId).replace(/^VL/, "");
  if (!/^PL[\w-]{2,62}$/.test(pid)) throw new Error("Playlist inválida.");
  if (!/^[\w-]{11}$/.test(String(videoId))) throw new Error("Faixa inválida.");
  requirePersonal();
  const client = await getClient();
  // Chamada direta (não `playlist.addVideos`): ela descarta o `status` do corpo e uma resposta 200 com falha pareceria sucesso
  // Sem force o YouTube confere duplicata (como o site); com force adiciona mesmo assim
  const res = await client.actions.execute("/browse/edit_playlist", {
    playlistId: pid,
    actions: [{ action: "ACTION_ADD_VIDEO", addedVideoId: String(videoId), ...(force ? {} : { dedupeOption: "DEDUPE_OPTION_CHECK" }) }]
  });
  const ok = res?.success && (!res.data?.status || res.data.status === "STATUS_SUCCEEDED");
  if (ok) return { playlistId: pid, videoId };
  if (!force && res?.data?.status === "STATUS_FAILED" && (await isInPlaylist(pid, String(videoId)))) {
    const err = new Error("A faixa já está nesta playlist.");
    err.duplicate = true;
    throw err;
  }
  throw new Error("Não foi possível adicionar à playlist.");
}

// Nova playlist (privada) já com a faixa
async function createPlaylist({ title, videoId }) {
  const name = String(title || "").trim().slice(0, 150);
  if (!name) throw new Error("Dê um nome à playlist.");
  if (!/^[\w-]{11}$/.test(String(videoId))) throw new Error("Faixa inválida.");
  requirePersonal();
  const client = await getClient();
  const res = await client.actions.execute("/playlist/create", {
    title: name,
    privacyStatus: "PRIVATE",
    videoIds: [String(videoId)]
  });
  const id = res?.data?.playlistId;
  if (!res?.success || typeof id !== "string") throw new Error("Não foi possível criar a playlist.");
  return { playlistId: id, title: name };
}

async function related(videoId) {
  if (!/^[\w-]{11}$/.test(String(videoId))) return { tracks: [] };
  const client = await getClient();
  const up = await client.music.getUpNext(String(videoId));
  // O primeiro item do "A seguir" é a própria faixa que está tocando
  return { tracks: dedupeTracks((up.contents || []).map((i) => toTrack(i))).filter((t) => t.id !== String(videoId)) };
}

// Letras: tenta sincronizada (LRCLIB), cai para texto simples do YouTube Music
const LYRICS_CACHE_MAX = 200;
const lyricsCache = new Map(); // `${id}|${externo?1:0}` → resultado com letra (LRU simples)

function plainLines(text) {
  return String(text).split(/\r?\n/).map((t, i) => ({ time: i, text: t }));
}

const LRCLIB_MAX_BYTES = 512 * 1024;

// Lê o corpo com teto de bytes (o timeout sozinho deixaria um corpo gigante encher a memória do main)
async function readCappedText(res, maxBytes) {
  const declared = Number(res.headers.get("content-length"));
  if (declared > maxBytes) throw new Error("Resposta grande demais.");
  const reader = res.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      reader.cancel().catch(() => {});
      throw new Error("Resposta grande demais.");
    }
    chunks.push(value);
  }
  return Buffer.concat(chunks).toString("utf8");
}

// 404 = sem letra para essa faixa (null); qualquer outra falha (5xx, 429, rede) lança, para o chamador
// não guardar no cache um resultado rebaixado por erro passageiro
async function lrclib(path, params) {
  const url = new URL(`https://lrclib.net/api/${path}`);
  for (const [k, v] of Object.entries(params)) if (v) url.searchParams.set(k, String(v).slice(0, 200));
  const res = await fetch(url, { signal: AbortSignal.timeout(8000), redirect: "error", headers: { "User-Agent": "YiMusic/1.0" } });
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`LRCLIB respondeu ${res.status}`);
  return JSON.parse(await readCappedText(res, LRCLIB_MAX_BYTES));
}

// Cadeia: get exato → get com título/artista normalizados → search por duração mais próxima.
// Devolve letra sincronizada; se só achar texto simples, devolve esse (ou null).
async function lrclibLyrics({ title, artist, album, duration }) {
  const dur = duration ? Math.round(duration) : 0;
  const cleanedTitle = cleanTitle(title);
  const cleanedArtist = primaryArtist(artist);
  const rawArtist = String(artist || "").split(",")[0].trim();
  let plain = null;
  const consider = (rec) => {
    if (!rec) return null;
    const synced = parseLrc(rec.syncedLyrics);
    if (synced.length) return { synced: true, lines: synced };
    if (!plain && rec.plainLyrics) plain = { synced: false, lines: plainLines(rec.plainLyrics) };
    return null;
  };

  const getSteps = [
    { track_name: title, artist_name: rawArtist, album_name: album, duration: dur },
    { track_name: cleanedTitle, artist_name: cleanedArtist, duration: dur }
  ];
  const seen = new Set();
  for (const params of getSteps) {
    const key = JSON.stringify(params);
    if (seen.has(key)) continue;
    seen.add(key);
    const hit = consider(await lrclib("get", params));
    if (hit) return hit;
  }

  const found = pickLyricsResult(await lrclib("search", { track_name: cleanedTitle, artist_name: cleanedArtist }), dur);
  const hit = consider(found);
  return hit || plain;
}

async function lyrics({ id, title, artist, album, duration }) {
  // O LRCLIB é um serviço de terceiros: recebe título/artista (revela o que o usuário ouve). Opt-out nas preferências.
  const external = externalLyricsAllowed();
  const cacheKey = /^[\w-]{11}$/.test(String(id)) ? `${id}|${external ? 1 : 0}` : "";
  const cached = cacheKey && lyricsCache.get(cacheKey);
  if (cached) {
    lyricsCache.delete(cacheKey);
    lyricsCache.set(cacheKey, cached);
    return cached;
  }
  let lrclibFailed = false; // erro passageiro no LRCLIB: o fallback vale agora, mas não fica no cache
  const remember = (result) => {
    if (cacheKey && result.lines.length && !(lrclibFailed && !result.synced)) {
      lyricsCache.set(cacheKey, result);
      if (lyricsCache.size > LYRICS_CACHE_MAX) lyricsCache.delete(lyricsCache.keys().next().value);
    }
    return result;
  };

  let plainFromLrclib = null;
  if (external) {
    try {
      const res = await lrclibLyrics({ title, artist, album, duration });
      if (res?.synced) return remember(res);
      plainFromLrclib = res;
    } catch {
      lrclibFailed = true; // segue para o fallback
    }
  }
  if (plainFromLrclib) return remember(plainFromLrclib);
  try {
    if (/^[\w-]{11}$/.test(String(id))) {
      const client = await getClient();
      const ly = await client.music.getLyrics(String(id));
      const text = txt(ly?.description);
      if (text) return remember({ synced: false, lines: plainLines(text) });
    }
  } catch {
    // sem letra
  }
  return { synced: false, lines: [] };
}

module.exports = {
  init,
  reset,
  search,
  home,
  playlist,
  album,
  likedSongs,
  library,
  libraryPlaylists,
  related,
  setLike,
  addToPlaylist,
  createPlaylist,
  lyrics
};
