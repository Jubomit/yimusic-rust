// Cliente do YouTube Music (Innertube) — executa SOMENTE no processo principal.
// Entrega ao renderer apenas dados públicos já normalizados (faixas, playlists, letras).
// A reprodução fica em electron/player.cjs (janela oculta do YouTube Music); cookies/tokens nunca saem daqui.
const crypto = require("crypto");
const { cleanTitle, primaryArtist, pickLyricsResult, parseLrc } = require("./lyrics-utils.cjs");
const {
  stripVl,
  dedupeCards,
  findRemoveAction,
  groupPlaylistItems,
  versionIdsFromUpNext,
  findDuplicate,
  interpretEditResponse,
  parseAddedTimes,
  findContinuationToken,
  copiesToRemove,
  setVideoIdFromAddResponse,
  buildReplaceActions
} = require("./playlist-utils.cjs");
const { vaultLoadFailed } = require("./vault.cjs");
const { classifyInnertubeError } = require("./security-utils.cjs");
const { apiFetch, netFetch } = require("./app-env.cjs");
const { rankSearchTracks, shelfItems, correctedQuery, videoIdFromQuery } = require("./search-utils.cjs");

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
  // O youtubei.js pede um avaliador de JS só para decifrar URLs de áudio. Aqui `retrieve_player` é false e a
  // reprodução é do player oculto: executar JS vindo do YouTube no main (privilégios de Node) fica recusado.
  Platform.shim.eval = async () => {
    throw new Error("Avaliação de JS do player não é permitida no processo main.");
  };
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
    return Innertube.create({ ...opts, fetch: apiFetch, cookie: session || undefined });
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
  searchCache.clear();
  members.clear();
  recentlyRemoved.clear();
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

const CHANNEL_ID_RE = /^UC[\w-]{22}$/;
// Rótulo de tipo que abre a 2ª coluna em resultados sem filtro ("Música • Artista • ...")
const TYPE_LABEL_RE = /^(m[uú]sica|song|v[ií]deo|video|epis[oó]dio|episode)$/i;

// Artista sem canal (sem browseId): o youtubei.js devolve artists [], mas o nome está na 2ª coluna
function flexArtistName(item) {
  const parts = txt(item?.flex_columns?.[1]?.title).split(" • ").map((p) => p.trim());
  if (TYPE_LABEL_RE.test(parts[0] || "")) parts.shift();
  const name = parts[0] || "";
  return parseClock(name) || /visualiza|views|reprodu|plays/i.test(name) ? "" : name.slice(0, 200);
}

// Logado, o "A seguir" embrulha cada item em PlaylistPanelVideoWrapper {primary, counterpart}
const unwrapUpNext = (i) => (i?.type === "PlaylistPanelVideoWrapper" ? i.primary : i);

function toTrack(item, fallback = {}) {
  const id = item?.id || item?.video_id || item?.endpoint?.payload?.videoId;
  if (!id || typeof id !== "string" || id.length !== 11) return null;
  // `[]` é truthy: escolhe a primeira lista que de fato tem nomes
  const nonEmpty = (l) => (Array.isArray(l) && l.length ? l : null);
  const ownList = nonEmpty(item.artists) || nonEmpty(item.authors) || (item.author ? [item.author] : []);
  const flexName = ownList.length || fallback.artist ? "" : flexArtistName(item);
  const artistList = ownList.length ? ownList : nonEmpty(fallback.artists) || (flexName ? [{ name: flexName }] : []);
  const artist =
    artistList.map((a) => a?.name || txt(a)).filter(Boolean).join(", ") || fallback.artist || "Artista desconhecido";
  // Cada artista com o id do canal (UC…), para abrir o perfil; sem id o nome fica só como texto
  const artists = artistList
    .map((a) => ({ name: a?.name || txt(a), id: CHANNEL_ID_RE.test(a?.channel_id || a?.id || "") ? a.channel_id || a.id : "" }))
    .filter((a) => a.name);
  const [color, secondaryColor] = colorFromId(id);
  return {
    id,
    title: txt(item.title) || fallback.title || "Sem título",
    artist,
    artists,
    // Videoclipe/upload ("Vídeos" do YouTube Music) ou faixa de áudio; o "Melhor resultado" mostra o tipo
    kind: item.item_type === "video" ? "video" : "song",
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

// Cartão de artista da aba "Artistas" (#31): nome + id de canal (UC…) + foto.
// Sem canal (id vazio), o cartão aparece mas não abre perfil. Duplicado por nome é descartado depois.
function toArtistCard(item) {
  const name = txt(item?.title) || txt(item?.flex_columns?.[0]?.title);
  if (!name) return null;
  const browseId = String(item?.id || item?.endpoint?.payload?.browseId || "");
  return {
    name,
    id: CHANNEL_ID_RE.test(browseId) ? browseId : "",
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
// "Melhor resultado" da busca sem filtro (MusicCardShelf) → faixa; artista/álbum no cartão não conta
function cardTrack(card) {
  const id = card?.on_tap?.payload?.videoId;
  if (!id) return null;
  const runs = card.subtitle?.runs || [];
  const artists = runs
    .filter((r) => CHANNEL_ID_RE.test(r?.endpoint?.payload?.browseId || ""))
    .map((r) => ({ name: r.text, channel_id: r.endpoint.payload.browseId }));
  // Subtítulo: "Vídeo • Artista • 53 mil visualizações • 2:57"
  const parts = txt(card.subtitle).split(" • ");
  const clock = parts.find((p) => parseClock(p));
  const item_type = /^v[ií]deo$/i.test(parts[0] || "") ? "video" : "song";
  return toTrack({ id, item_type, title: card.title, artists, duration: { text: clock || "" }, thumbnail: card.thumbnail }, { artist: parts[1] || "" });
}

// Link colado na busca: a faixa do link e nada mais (texto de URL não rende resultado útil)
async function trackFromLink(client, videoId) {
  try {
    const up = await client.music.getUpNext(videoId);
    // O id colado pode ser a versão principal ou a contraparte (música × videoclipe)
    const candidates = (up.contents || []).flatMap((i) =>
      i?.type === "PlaylistPanelVideoWrapper" ? [i.primary, ...(i.counterpart || [])] : [i]
    );
    const track = toTrack(candidates.find((i) => (i?.video_id || i?.id) === videoId));
    return track ? { tracks: [track], playlists: [], fromLink: true } : null;
  } catch (err) {
    console.warn("[YTM] Link na busca não abriu:", err?.message);
    return null;
  }
}

// Cada busca faz 4 pedidos ao YouTube: a mesma consulta repetida (voltar à aba, "Recentes", digitar e apagar)
// usa o resultado dos últimos minutos. Chave por sessão (troca de conta não reaproveita); limpo em reset().
const SEARCH_CACHE_MAX = 50;
const SEARCH_CACHE_TTL_MS = 3 * 60_000;
const searchCache = new Map(); // `${ytKey}|${consulta}` → { at, result }

async function search(query) {
  const q = String(query || "").trim().slice(0, 200);
  if (!q) return { tracks: [], playlists: [] };
  const client = await getClient();
  const linkId = videoIdFromQuery(q);
  if (linkId) return (await trackFromLink(client, linkId)) || { tracks: [], playlists: [], fromLink: true };
  const cacheKey = `${ytKey}|${q.toLowerCase().replace(/\s+/g, " ")}`;
  const hit = searchCache.get(cacheKey);
  if (hit && Date.now() - hit.at < SEARCH_CACHE_TTL_MS) {
    searchCache.delete(cacheKey); // LRU: volta para o fim
    searchCache.set(cacheKey, hit);
    return hit.result;
  }
  const failures = [];
  const settle = (p) =>
    p.catch((err) => {
      failures.push(err);
      return null;
    });
  // "Músicas" do YouTube Music não traz videoclipes, covers, remixes nem uploads: eles são "Vídeos".
  // A busca sem filtro só serve para o "Melhor resultado" do próprio YouTube (acerta até com erro de digitação)
  const [songs, videos, playlists, artists, all] = await Promise.all([
    settle(client.music.search(q, { type: "song" })),
    settle(client.music.search(q, { type: "video" })),
    settle(client.music.search(q, { type: "playlist" })),
    settle(client.music.search(q, { type: "artist" })),
    settle(client.music.search(q))
  ]);
  // Todas falharam: propaga (offline/sessão revogada) em vez de fingir "sem resultados".
  // Sessão revogada numa só também propaga: o resto respondendo esconderia a revogação.
  const revoked = failures.find((err) => classifyInnertubeError(err) === "revoked");
  if (revoked) throw revoked;
  if (failures.length === 5) throw failures[0];
  const songItems = shelfItems(songs, "songs");
  const videoItems = shelfItems(videos, "videos");
  const plItems = shelfItems(playlists, "playlists");
  const artistItems = shelfItems(artists, "artists");
  const songTracks = songItems.map((i) => toTrack(i));
  const videoTracks = videoItems.map((i) => toTrack(i));
  const top = cardTrack((all?.contents || []).find((c) => c?.type === "MusicCardShelf"));
  const corrected = correctedQuery(songs) || correctedQuery(videos) || correctedQuery(all);
  // Aba "Artistas" (#31): sem repetir nome; canal sem id (UC…) entra sem abrir perfil
  const seenArtists = new Set();
  const artistCards = artistItems
    .map(toArtistCard)
    .filter((a) => a && !seenArtists.has(a.name) && seenArtists.add(a.name))
    .slice(0, 12);
  const result = {
    tracks: rankSearchTracks(q, songTracks, videoTracks, { top, corrected }),
    playlists: dedupeCards(plItems.map(toPlaylistCard)),
    // Aba "Vídeos" (#32): os videoclipes crus (a aba "Músicas" os mistura por ranking)
    videos: dedupeTracks(videoTracks),
    artists: artistCards,
    correctedQuery: corrected
  };
  // Resultado parcial (alguma consulta falhou) não fica guardado: a próxima tentativa busca de novo
  if (!failures.length) {
    searchCache.set(cacheKey, { at: Date.now(), result });
    if (searchCache.size > SEARCH_CACHE_MAX) searchCache.delete(searchCache.keys().next().value);
  }
  return result;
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

// Item da playlist → faixa + setVideoId da cópia (do menu "Remover da playlist", só em playlist do próprio usuário)
function playlistEntry(item, cover) {
  const track = toTrack(item, { cover });
  if (!track) return null;
  const remove = findRemoveAction((item.menu?.items || []).map((m) => m?.endpoint?.payload));
  return { track, setVideoId: remove?.setVideoId || null };
}

// Segue as continuações da playlist (cada página traz ~100 faixas). Faixas únicas (a fila não aceita id repetido),
// com as cópias em `setVideoIds`/`copies`; `editable` = playlist do usuário (os itens têm "Remover da playlist")
async function playlist(id) {
  const pid = String(id || "").replace(/^VL/, "");
  if (!/^[\w-]{2,64}$/.test(pid)) throw new Error("Playlist inválida.");
  const client = await getClient();
  let pl = await client.music.getPlaylist(pid);
  const header = playlistHeader(pl);
  const entries = (pl.items || []).map((i) => playlistEntry(i, header.cover)).filter(Boolean);
  const unique = () => new Set(entries.map((e) => e.track.id)).size;
  let complete = !pl.has_continuation;
  // Teto de páginas + tolerância: falha numa continuação devolve o que já foi lido
  for (let page = 0; pl.has_continuation && unique() < PLAYLIST_MAX_TRACKS && page < PLAYLIST_MAX_PAGES; page++) {
    try {
      pl = await pl.getContinuation();
    } catch (err) {
      console.warn("[YTM] Continuação da playlist falhou:", err?.message);
      break;
    }
    entries.push(...(pl.items || []).map((i) => playlistEntry(i, header.cover)).filter(Boolean));
    complete = !pl.has_continuation;
  }
  // Playlist vazia criada pelo usuário não tem itens com setVideoId, mas o cabeçalho traz ações de edição/exclusão
  const headerEditable = entries.length === 0 && /deletePlaylist|playlistEdit|ACTION_SET_PLAYLIST/i.test(JSON.stringify(pl?.header || {}));
  const editable = /^PL/.test(pid) && (entries.some((e) => e.setVideoId) || headerEditable);
  const grouped = groupPlaylistItems(withoutRecentlyRemoved(pid, entries));
  const { duplicates } = grouped;
  let tracks = grouped.tracks;
  // "Adicionadas (recentes)": horário em que a faixa entrou (voteSortValue, s → ms; com cópias vale a mais recente).
  // Só playlists do usuário; "LM" já vem do mais novo para o mais antigo, e sem addedAt a ordem original vale.
  if (/^PL/.test(pid) && tracks.length) {
    try {
      const times = await addedTimes(pid);
      if (times.size) {
        tracks = tracks.map((t) => {
          const secs = t.setVideoIds.map((s) => times.get(s)).filter(Number.isFinite);
          return secs.length ? { ...t, addedAt: Math.max(...secs) * 1000 } : t;
        });
      }
    } catch (err) {
      console.warn("[YTM] Horário de adição indisponível:", err?.message);
    }
  }
  if (/^PL/.test(pid)) {
    members.delete(pid); // reinserir move para o fim (LRU simples)
    members.set(pid, { tracks, at: Date.now() });
    if (members.size > MEMBERS_CACHE_MAX) members.delete(members.keys().next().value);
  }
  return { id: pid, ...header, tracks, duplicates, editable, complete };
}

// Álbum: o Innertube devolve outra estrutura (contents = faixas)
async function album(browseId) {
  const client = await getClient();
  const al = await client.music.getAlbum(String(browseId));
  const header = playlistHeader(al);
  // As faixas do álbum não trazem artista: ele está no cabeçalho (strapline, com o id do canal)
  const runs = al?.header?.strapline_text_one?.runs || [];
  const artists = runs
    .map((r) => ({ name: String(r?.text || "").trim(), id: r?.endpoint?.payload?.browseId || "" }))
    .filter((a) => a.name && CHANNEL_ID_RE.test(a.id));
  const artist = artists.map((a) => a.name).join(", ") || txt(al?.header?.strapline_text_one);
  const fallback = { cover: header.cover, album: header.name, artist, artists };
  const tracks = dedupeTracks((al.contents || []).map((i) => toTrack(i, fallback)));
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

// ==========================================
// Edição de playlists
// ==========================================
// Membros conhecidos por playlist (leitura recente + o que o app adicionou depois): pré-checagem de duplicata
// sem ler a playlist inteira a cada adição. Escrita feita fora do app há menos de 60 s escapa do cache, mas o
// DEDUPE_OPTION_CHECK do YouTube ainda pega o id idêntico.
const MEMBERS_TTL_MS = 60_000;
const MEMBERS_CACHE_MAX = 20;
const members = new Map(); // pid → { tracks, at }
const playlistLocks = new Map(); // pid → fim da última operação

// Leitura logo depois de remover ainda pode trazer a cópia removida (medido em 2026-10-21), e o YouTube aceita remover
// de novo uma cópia que já saiu sem dar erro: o que o app removeu fica fora das leituras por 2 min
const REMOVED_TTL_MS = 120_000;
const recentlyRemoved = new Map(); // pid → Map(setVideoId → quando)

function markRemoved(pid, setVideoIds) {
  const now = Date.now();
  const map = recentlyRemoved.get(pid) || new Map();
  for (const [id, at] of map) if (now - at > REMOVED_TTL_MS) map.delete(id);
  for (const id of setVideoIds) map.set(id, now);
  recentlyRemoved.set(pid, map);
}

function withoutRecentlyRemoved(pid, entries) {
  const map = recentlyRemoved.get(pid);
  if (!map) return entries;
  const now = Date.now();
  return entries.filter((e) => !(e.setVideoId && map.has(e.setVideoId) && now - map.get(e.setVideoId) <= REMOVED_TTL_MS));
}

// Operações na mesma playlist em série: duas adições simultâneas da mesma faixa não passam juntas pela checagem
function withPlaylistLock(pid, fn) {
  const prev = playlistLocks.get(pid) || Promise.resolve();
  const run = prev.then(fn);
  const tail = run.catch(() => {});
  playlistLocks.set(pid, tail);
  tail.then(() => {
    if (playlistLocks.get(pid) === tail) playlistLocks.delete(pid);
  });
  return run;
}

// Só playlists criadas por usuário (PL...): álbuns (MPRE/OLAK), mixes (RD), curtidas (LM) e afins não aceitam faixas
function userPlaylistId(playlistId) {
  const pid = String(playlistId).replace(/^VL/, "");
  if (!/^PL[\w-]{2,62}$/.test(pid)) throw new Error("Playlist inválida.");
  return pid;
}

function needVideo(videoId) {
  if (!/^[\w-]{11}$/.test(String(videoId))) throw new Error("Faixa inválida.");
  return String(videoId);
}

async function knownMembers(pid, { fresh = false } = {}) {
  const cached = members.get(pid);
  if (!fresh && cached && Date.now() - cached.at < MEMBERS_TTL_MS) return cached.tracks;
  return (await playlist(pid)).tracks;
}

// Outras versões da mesma música (versão "música" × videoclipe). Medido em 2026-10-21: com a música na playlist,
// adicionar o videoclipe dela volta STATUS_SUCCEEDED mesmo com DEDUPE_OPTION_CHECK, e o YouTube Music mostra os dois
// itens como a música (a mesma faixa 2x). Falha aqui só tira essa camada.
async function versionIds(videoId) {
  try {
    const client = await getClient();
    const up = await client.music.getUpNext(videoId);
    return versionIdsFromUpNext(up.contents?.[0], videoId);
  } catch (err) {
    console.warn("[YTM] Versões da faixa indisponíveis:", err?.message);
    return [];
  }
}

// null = não está. Leitura que falha não bloqueia a adição (o YouTube ainda confere o id idêntico)
async function existingCopy(pid, videoId, opts) {
  let tracks;
  try {
    tracks = await knownMembers(pid, opts);
  } catch (err) {
    console.warn("[YTM] Leitura da playlist para checar duplicata falhou:", err?.message);
    return null;
  }
  return findDuplicate(tracks, videoId) || findDuplicate(tracks, videoId, await versionIds(videoId));
}

function duplicateError(dup) {
  const title = dup.track?.title || "";
  const err = new Error(
    dup.kind === "version"
      ? `Outra versão desta música${title ? ` ("${title}")` : ""} já está nesta playlist.`
      : "A faixa já está nesta playlist."
  );
  err.duplicate = true;
  err.version = dup.kind === "version";
  err.existingTitle = title;
  return err;
}

// O app acabou de adicionar: entra no cache sem reler (a leitura logo depois da escrita pode vir sem a faixa)
function rememberAdded(pid, videoId) {
  const cached = members.get(pid);
  if (cached && !cached.tracks.some((t) => t.id === videoId)) {
    cached.tracks = [...cached.tracks, { id: videoId, title: "", setVideoIds: [], copies: 1 }];
  }
}

// Chamada direta (não `playlist.addVideos/removeVideos`): elas descartam o `status` e um 200 com falha pareceria sucesso
async function editPlaylistRaw(pid, actions) {
  const client = await getClient();
  const res = await client.actions.execute("/browse/edit_playlist", { playlistId: pid, actions });
  return { result: interpretEditResponse(res), data: res?.data };
}

async function editPlaylist(pid, actions) {
  return (await editPlaylistRaw(pid, actions)).result;
}

async function addToPlaylist({ playlistId, videoId, force = false }) {
  const pid = userPlaylistId(playlistId);
  const vid = needVideo(videoId);
  requirePersonal();
  return withPlaylistLock(pid, async () => {
    // Sem force: o app confere antes (id e outras versões) e o YouTube confere de novo (DEDUPE_OPTION_CHECK)
    if (!force) {
      const dup = await existingCopy(pid, vid);
      if (dup) throw duplicateError(dup);
    }
    const result = await editPlaylist(pid, [
      { action: "ACTION_ADD_VIDEO", addedVideoId: vid, ...(force ? {} : { dedupeOption: "DEDUPE_OPTION_CHECK" }) }
    ]);
    if (result === "ok") {
      rememberAdded(pid, vid);
      return { playlistId: pid, videoId: vid };
    }
    members.delete(pid);
    // Recusado com DEDUPE_OPTION_CHECK: confirma lendo (a duplicata volta igual a outras falhas, sem diálogo)
    if (!force) {
      const dup = await existingCopy(pid, vid, { fresh: true });
      if (dup) throw duplicateError(dup);
    }
    throw new Error("Não foi possível adicionar à playlist.");
  });
}

// Remove uma cópia (setVideoId); sem setVideoId, a última cópia da faixa. Confere numa leitura nova que a cópia
// ainda existe: remover de novo o mesmo setVideoId não pode parecer sucesso
async function removeFromPlaylist({ playlistId, videoId, setVideoId }) {
  const pid = userPlaylistId(playlistId);
  const vid = needVideo(videoId);
  requirePersonal();
  return withPlaylistLock(pid, async () => {
    const { tracks, editable } = await playlist(pid);
    if (!editable) throw new Error("Só dá para remover faixas das suas playlists.");
    const copies = tracks.find((t) => t.id === vid)?.setVideoIds || [];
    const target = setVideoId ? (copies.includes(setVideoId) ? setVideoId : null) : copies.at(-1);
    if (!target) throw new Error("A faixa já não está nesta playlist.");
    members.delete(pid);
    const result = await editPlaylist(pid, [{ action: "ACTION_REMOVE_VIDEO", setVideoId: target, removedVideoId: vid }]);
    if (result !== "ok") throw new Error("Não foi possível remover da playlist.");
    markRemoved(pid, [target]);
    return { playlistId: pid, videoId: vid, setVideoId: target };
  });
}

// Troca uma cópia por outra faixa na MESMA posição (vale também no YouTube Music do navegador: é a playlist da conta).
// Adiciona a nova, move para antes da antiga e (pedido seguinte) remove a antiga. Se mover/remover falha, tira a nova (não deixa as duas).
// Devolve os setVideoId para o "Desfazer" (substituir de volta).
async function replaceInPlaylist({ playlistId, oldVideoId, oldSetVideoId, newVideoId, force = false }) {
  const pid = userPlaylistId(playlistId);
  const oldVid = needVideo(oldVideoId);
  const newVid = needVideo(newVideoId);
  if (oldVid === newVid) throw new Error("Escolha uma música diferente da atual.");
  requirePersonal();
  return withPlaylistLock(pid, async () => {
    const { tracks, editable } = await playlist(pid);
    if (!editable) throw new Error("Só dá para substituir faixas das suas playlists.");
    const oldCopies = tracks.find((t) => t.id === oldVid)?.setVideoIds || [];
    const oldSet = oldSetVideoId ? (oldCopies.includes(oldSetVideoId) ? oldSetVideoId : null) : oldCopies.at(-1);
    if (!oldSet) throw new Error("A faixa já não está nesta playlist.");
    if (!force) {
      const dup = findDuplicate(tracks, newVid) || findDuplicate(tracks, newVid, await versionIds(newVid));
      if (dup) throw duplicateError(dup);
    }
    const before = new Set(tracks.find((t) => t.id === newVid)?.setVideoIds || []);
    members.delete(pid);
    const added = await editPlaylistRaw(pid, [{ action: "ACTION_ADD_VIDEO", addedVideoId: newVid }]);
    if (added.result !== "ok") throw new Error("Não foi possível adicionar a nova música à playlist.");
    // setVideoId da cópia nova: na resposta do add; se faltar, relê (a leitura logo após a escrita pode vir sem ela)
    let newSet = setVideoIdFromAddResponse(added.data, newVid);
    for (let i = 0; !newSet && i < 6; i++) {
      if (i > 0) await new Promise((r) => setTimeout(r, 1000));
      const copies = (await playlist(pid)).tracks.find((t) => t.id === newVid)?.setVideoIds || [];
      newSet = copies.find((s) => !before.has(s)) || null;
    }
    if (!newSet) throw new Error("A nova música entrou na playlist, mas não deu para posicioná-la. Remova-a à mão se sobrar.");
    // Move e remove em pedidos separados: num pedido só a ordem de aplicação não é garantida, e remover a antiga antes
    // de mover deixaria o move sem referência (a nova ficaria no fim)
    const [move, remove] = buildReplaceActions({ newSetVideoId: newSet, oldSetVideoId: oldSet, oldVideoId: oldVid });
    const failSwap = async () => {
      // Desfaz o add para não ficar com as duas (a antiga continua no lugar)
      const undone = await editPlaylist(pid, [{ action: "ACTION_REMOVE_VIDEO", setVideoId: newSet, removedVideoId: newVid }]).catch(() => "failed");
      if (undone === "ok") markRemoved(pid, [newSet]);
      throw new Error("Não foi possível substituir a música.");
    };
    if ((await editPlaylist(pid, [move]).catch(() => "failed")) !== "ok") await failSwap();
    if ((await editPlaylist(pid, [remove]).catch(() => "failed")) !== "ok") await failSwap();
    markRemoved(pid, [oldSet]);
    members.delete(pid);
    return { playlistId: pid, oldVideoId: oldVid, oldSetVideoId: oldSet, newVideoId: newVid, newSetVideoId: newSet };
  });
}

// Horário em que cada cópia entrou (voteSortValue), da resposta crua: o youtubei.js não guarda o playlistItemData
async function addedTimes(pid) {
  const client = await getClient();
  const times = new Map();
  let res = await client.actions.execute("/browse", { browseId: "VL" + pid, client: "YTMUSIC", parse: false });
  for (let page = 0; page <= PLAYLIST_MAX_PAGES; page++) {
    const text = JSON.stringify(res?.data || {});
    for (const [k, v] of parseAddedTimes(text)) times.set(k, v);
    const token = findContinuationToken(text);
    if (!token) break;
    res = await client.actions.execute("/browse", { continuation: token, client: "YTMUSIC", parse: false });
  }
  return times;
}

// Tira as cópias repetidas num pedido só; fica a mais antiga de cada faixa (a original)
async function removeDuplicates({ playlistId }) {
  const pid = userPlaylistId(playlistId);
  requirePersonal();
  return withPlaylistLock(pid, async () => {
    const { tracks, editable } = await playlist(pid);
    if (!editable) throw new Error("Só dá para editar as suas playlists.");
    const repeated = tracks.filter((t) => t.setVideoIds.length > 1);
    if (repeated.length === 0) return { playlistId: pid, removed: 0 };
    let times = null;
    try {
      times = await addedTimes(pid);
    } catch (err) {
      console.warn("[YTM] Horário das cópias indisponível:", err?.message);
    }
    const actions = repeated.flatMap((t) =>
      copiesToRemove(t.setVideoIds, times).map((setVideoId) => ({ action: "ACTION_REMOVE_VIDEO", setVideoId, removedVideoId: t.id }))
    );
    members.delete(pid);
    const result = await editPlaylist(pid, actions);
    if (result !== "ok") throw new Error("Não foi possível remover as repetidas.");
    markRemoved(pid, actions.map((a) => a.setVideoId));
    return { playlistId: pid, removed: actions.length };
  });
}

// Renomeia e/ou edita a descrição de uma playlist do próprio usuário
async function updatePlaylist({ playlistId, title, description }) {
  const pid = userPlaylistId(playlistId);
  requirePersonal();
  const actions = [];
  if (title !== undefined) {
    const name = String(title || "").trim().slice(0, 150);
    if (!name) throw Object.assign(new Error("Dê um nome à playlist."), { invalidInput: true });
    actions.push({ action: "ACTION_SET_PLAYLIST_NAME", playlistName: name });
  }
  if (description !== undefined) {
    if (typeof description !== "string") throw Object.assign(new Error("Descrição inválida."), { invalidInput: true });
    actions.push({ action: "ACTION_SET_PLAYLIST_DESCRIPTION", playlistDescription: description.trim().slice(0, 1000) });
  }
  if (actions.length === 0) throw Object.assign(new Error("Nada para atualizar."), { invalidInput: true });
  return withPlaylistLock(pid, async () => {
    const result = await editPlaylist(pid, actions);
    if (result === "failed") throw new Error("Não foi possível atualizar a playlist.");
    return { playlistId: pid };
  });
}

// Apaga uma playlist criada pelo próprio usuário
async function deletePlaylist({ playlistId }) {
  const pid = userPlaylistId(playlistId);
  requirePersonal();
  return withPlaylistLock(pid, async () => {
    const client = await getClient();
    const res = await client.actions.execute("/playlist/delete", { playlistId: pid });
    members.delete(pid);
    if (!res?.success) throw new Error("Não foi possível apagar a playlist.");
    return { playlistId: pid };
  });
}

// Nova playlist (privada) já com uma faixa ou lista de faixas (ex.: salvar fila)
async function createPlaylist({ title, videoId, videoIds }) {
  const name = String(title || "").trim().slice(0, 150);
  if (!name) throw new Error("Dê um nome à playlist.");
  const rawIds = Array.isArray(videoIds) ? videoIds : [videoId];
  const ids = [...new Set(rawIds.map((v) => String(v || "")).filter((v) => /^[\w-]{11}$/.test(v)))].slice(0, 200);
  if (ids.length === 0 || (Array.isArray(videoIds) && ids.length !== new Set(videoIds).size && videoIds.some((v) => !/^[\w-]{11}$/.test(String(v || ""))))) {
    throw new Error("Faixa inválida.");
  }
  requirePersonal();
  const client = await getClient();
  const res = await client.actions.execute("/playlist/create", {
    title: name,
    privacyStatus: "PRIVATE",
    videoIds: ids
  });
  const id = res?.data?.playlistId;
  if (!res?.success || typeof id !== "string") throw new Error("Não foi possível criar a playlist.");
  return { playlistId: id, title: name };
}

// Perfil de artista: cabeçalho, TODAS as músicas (a prateleira "Músicas" abre uma playlist completa, com continuações)
// e as demais prateleiras (álbuns, singles, vídeos...) com o título que o YouTube devolve (localizado).
async function artist(channelId) {
  const id = String(channelId || "");
  if (!CHANNEL_ID_RE.test(id)) throw new Error("Artista inválido.");
  const client = await getClient();
  const page = await client.music.getArtist(id);
  const h = page.header;
  const name = txt(h?.title) || "Artista";
  const out = { id, name, description: txt(h?.description), cover: pickThumb(h) || "", tracks: [], sections: [] };
  // Item da página sem artista listado é deste artista: nome e link certos (antes "Artista desconhecido" e sem link)
  const own = (t) =>
    t && !t.artists.length ? { ...t, artist: t.artist === "Artista desconhecido" ? name : t.artist, artists: [{ name, id }] } : t;

  for (const section of page.sections || []) {
    try {
      if (section.type === "MusicShelf") {
        if (out.tracks.length) continue; // só a 1ª prateleira de músicas
        const ownTracks = dedupeTracks((section.contents || []).map((i) => toTrack(i, { artist: name })));
        const browseId = section.endpoint?.payload?.browseId;
        let all = [];
        if (typeof browseId === "string" && browseId) {
          try {
            all = (await playlist(browseId)).tracks;
          } catch (err) {
            console.warn("[YTM] Músicas do artista (ver tudo) falharam:", err?.message);
          }
        }
        out.tracks = (all.length >= ownTracks.length ? all : ownTracks).map(own);
      } else {
        const items = section.contents || [];
        const title = txt(section.header?.title);
        const tracks = dedupeTracks(items.map((i) => (i.item_type === "video" || i.item_type === "song" ? toTrack(i, { artist: name }) : null))).map(own);
        const playlists = dedupeCards(items.map(toPlaylistCard));
        if (title && (tracks.length || playlists.length)) out.sections.push({ title, tracks, playlists });
      }
    } catch (err) {
      console.warn("[YTM] Seção do artista ignorada:", err?.message);
    }
  }
  return out;
}

async function related(videoId) {
  if (!/^[\w-]{11}$/.test(String(videoId))) return { tracks: [] };
  const client = await getClient();
  const up = await client.music.getUpNext(String(videoId));
  // O primeiro item do "A seguir" é a própria faixa que está tocando
  return {
    tracks: dedupeTracks((up.contents || []).map((i) => toTrack(unwrapUpNext(i)))).filter((t) => t.id !== String(videoId))
  };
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
  const res = await netFetch(url, { signal: AbortSignal.timeout(8000), redirect: "error", headers: { "User-Agent": "YiMusic/1.0" } });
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
  // Falha passageira numa etapa (503 em título fora da base) não derruba as outras; limite (429) para a cadeia
  let failure = null;
  const attempt = async (kind, params) => {
    try {
      return await lrclib(kind, params);
    } catch (err) {
      if (/\b429\b/.test(String(err?.message))) throw err;
      failure = err;
      return null;
    }
  };
  const seen = new Set();
  for (const params of getSteps) {
    const key = JSON.stringify(params);
    if (seen.has(key)) continue;
    seen.add(key);
    const hit = consider(await attempt("get", params));
    if (hit) return hit;
  }

  const found = pickLyricsResult(await attempt("search", { track_name: cleanedTitle, artist_name: cleanedArtist }), dur);
  const hit = consider(found) || plain;
  // Nada achado e alguma etapa falhou: erro (o chamador usa o fallback do YouTube sem guardar no cache)
  if (!hit && failure) throw failure;
  return hit;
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
  removeFromPlaylist,
  replaceInPlaylist,
  artist,
  removeDuplicates,
  updatePlaylist,
  deletePlaylist,
  createPlaylist,
  lyrics
};
