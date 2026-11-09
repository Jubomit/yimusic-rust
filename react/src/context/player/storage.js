import { EQUALIZER_PRESETS } from "../../data/mockData.js";
import { cleanArtists } from "../../utils/trackArtists.js";

// Faixa "vazia" exibida enquanto nada foi escolhido para tocar
export const EMPTY_TRACK = {
  id: "",
  title: "Nada tocando",
  artist: "Escolha uma música",
  album: "",
  duration: 0,
  cover: "",
  color: "#ff0033",
  secondaryColor: "#7928ca",
  genre: "",
  plays: "",
  lyrics: []
};

// Chaves do localStorage (ver tabela no CLAUDE.md, seção 7)
export const PREFS_KEY = "ytm_player_prefs";
export const SESSION_KEY = "ytm_player_session";
export const ACCOUNT_KEY = "ytm_user_account";
export const LIKED_KEY = "ytm_liked_tracks";
export const PRIVATE_PLAYLISTS_KEY = "ytm_private_playlists";
export const SAVED_PLAYLISTS_KEY = "ytm_saved_playlists";
export const DESKTOP_PREFS_KEY = "ytm_desktop_prefs";
export const LYRICS_OFFSETS_KEY = "ytm_lyrics_offsets";
export const SEARCH_HISTORY_KEY = "ytm_search_history";
export const HISTORY_KEY = "ytm_play_history";
// [FEATURE:DOWNLOADS] INÍCIO
export const AUTO_DOWNLOAD_KEY = "ytm_auto_download";
// #53: cota de espaço dos downloads em GB (0 = ilimitado). Do computador: sobrevive ao logout.
export const DOWNLOADS_QUOTA_KEY = "ytm_downloads_quota";
// [FEATURE:DOWNLOADS] FIM

const MAX_SAVED_QUEUE = 100;
const MAX_SAVED_HISTORY = 100;
const TRACK_FIELDS = ["id", "title", "artist", "album", "duration", "cover", "color", "secondaryColor"];

export const readJson = (key) => {
  try {
    const raw = localStorage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
};

export const writeJson = (key, value) => {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* sem armazenamento: vale só nesta sessão */
  }
};

export const removeKeys = (...keys) => {
  try {
    for (const k of keys) localStorage.removeItem(k);
  } catch (e) {
    console.warn("Erro ao limpar dados locais:", e);
  }
};

// Valor adulterado (objeto, números...) derrubaria `.includes`: aceita só array de strings
export const readStringArray = (key) => {
  const parsed = readJson(key);
  // Teto: lista editada com 100 mil itens era lida e regravada inteira
  return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string" && x.length <= 200).slice(0, 5000) : [];
};

// Preferências do player (volume, mudo, repeat, shuffle, EQ)
const sanitizeCustomPresets = (raw) => {
  if (!Array.isArray(raw)) return [];
  const out = [];
  const seen = new Set();
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const id = typeof item.id === "string" ? item.id.trim().slice(0, 48) : "";
    const name = typeof item.name === "string" ? item.name.trim().slice(0, 32) : "";
    if (!id || !name || seen.has(id)) continue;
    if (!Array.isArray(item.gains) || item.gains.length !== 5 || !item.gains.every((g) => Number.isFinite(g) && Math.abs(g) <= 24)) continue;
    const preamp = typeof item.preamp === "number" && Number.isFinite(item.preamp) ? Math.max(-12, Math.min(12, item.preamp)) : 0;
    seen.add(id);
    out.push({ id, name, gains: item.gains.map(Number), preamp });
    if (out.length >= 20) break;
  }
  return out;
};

export const loadPrefs = () => {
  const p = readJson(PREFS_KEY);
  const prefs = {
    volume: 0.8,
    muted: false,
    repeat: "all",
    shuffle: false,
    autoRadio: true,
    normalize: true,
    rate: 1,
    compressor: false,
    historyEnabled: true,
    lyricsFontSize: 32, // #14 (Fase 4): tamanho da fonte das letras (12–48 px)
    eqPreset: "flat",
    eqGains: [0, 0, 0, 0, 0],
    eqPreamp: 0,
    customEqPresets: []
  };
  if (!p || typeof p !== "object") return prefs;
  if (typeof p.autoRadio === "boolean") prefs.autoRadio = p.autoRadio;
  if (typeof p.normalize === "boolean") prefs.normalize = p.normalize;
  if (typeof p.volume === "number" && p.volume >= 0 && p.volume <= 1) prefs.volume = p.volume;
  if (typeof p.muted === "boolean") prefs.muted = p.muted;
  if (["off", "all", "one"].includes(p.repeat)) prefs.repeat = p.repeat;
  if (typeof p.shuffle === "boolean") prefs.shuffle = p.shuffle;
  // Velocidade de reprodução (0.5×–2×) e compressor de áudio; histórico ligado por padrão (#59)
  if (typeof p.rate === "number" && Number.isFinite(p.rate) && p.rate >= 0.5 && p.rate <= 2) prefs.rate = p.rate;
  if (typeof p.compressor === "boolean") prefs.compressor = p.compressor;
  if (typeof p.historyEnabled === "boolean") prefs.historyEnabled = p.historyEnabled;
  // #14 (Fase 4): tamanho da fonte das letras (12–48 px, inteiro)
  if (typeof p.lyricsFontSize === "number" && Number.isFinite(p.lyricsFontSize)) {
    prefs.lyricsFontSize = Math.round(Math.max(12, Math.min(48, p.lyricsFontSize)));
  }
  if (typeof p.eqPreamp === "number" && Number.isFinite(p.eqPreamp) && Math.abs(p.eqPreamp) <= 12) {
    prefs.eqPreamp = p.eqPreamp;
  }
  prefs.customEqPresets = sanitizeCustomPresets(p.customEqPresets);
  if (Array.isArray(p.eqGains) && p.eqGains.length === 5 && p.eqGains.every((g) => Number.isFinite(g) && Math.abs(g) <= 24)) {
    prefs.eqGains = p.eqGains;
    const isBuiltIn = typeof p.eqPreset === "string" && Object.hasOwn(EQUALIZER_PRESETS, p.eqPreset);
    const isCustomSaved =
      typeof p.eqPreset === "string" &&
      p.eqPreset.startsWith("user:") &&
      prefs.customEqPresets.some((cp) => `user:${cp.id}` === p.eqPreset);
    prefs.eqPreset = p.eqPreset === "custom" || isBuiltIn || isCustomSaved ? p.eqPreset : "custom";
  }
  return prefs;
};

// Campo salvo só vale com o mesmo tipo do padrão (um localStorage editado não pode derrubar a renderização)
const isValidTrackField = (key, value) =>
  value !== undefined && typeof value === typeof EMPTY_TRACK[key] && (typeof value !== "number" || Number.isFinite(value));

// Última sessão (fila, faixa, tempo)
export const loadSession = () => {
  const s = readJson(SESSION_KEY);
  if (!s || !Array.isArray(s.queue)) return null;
  const queue = s.queue
    .filter((t) => t && typeof t.id === "string" && /^[\w-]{11}$/.test(t.id))
    .slice(0, MAX_SAVED_QUEUE)
    .map((t) => {
      // Base sem os textos de "nada tocando": faixa restaurada com título inválido não vira "Nada tocando"
      const track = { ...EMPTY_TRACK, title: "Sem título", artist: "Artista desconhecido", ...Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]]).filter(([k, v]) => isValidTrackField(k, v))) };
      // Links de artista (PlayerBar, fila, "Ir para o artista"); sessão salva antes deles não tem o campo
      const artists = cleanArtists(t.artists);
      return artists.length ? { ...track, artists } : track;
    });
  if (!queue.length) return null;
  let index = Number.isInteger(s.index) && s.index >= 0 && s.index < queue.length ? s.index : 0;
  // O índice salvo não bate com a faixa salva (fila editada/filtrada): procura pelo id
  if (typeof s.currentId === "string" && queue[index]?.id !== s.currentId) {
    const found = queue.findIndex((t) => t.id === s.currentId);
    if (found !== -1) index = found;
  }
  // Tempo além da duração (sessão editada) mostrava "27:46:39 / 3:33": começa do 0
  const dur = queue[index].duration;
  const time = Number.isFinite(s.time) && s.time > 0 && !(dur > 0 && s.time >= dur) ? s.time : 0;
  return { queue, index, time };
};

// Fila maior que o teto: salva uma janela de MAX_SAVED_QUEUE faixas em volta da atual
// (antes cortava as 100 primeiras e a faixa 150 voltava como a 100)
export const saveSession = ({ queue, index, time }) => {
  const start = Math.max(0, Math.min(index - Math.floor(MAX_SAVED_QUEUE / 2), queue.length - MAX_SAVED_QUEUE));
  writeJson(SESSION_KEY, {
    queue: queue
      .slice(start, start + MAX_SAVED_QUEUE)
      .map((t) => ({ ...Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]])), artists: cleanArtists(t.artists) })),
    index: index - start,
    currentId: queue[index]?.id || "",
    time: Math.floor(time)
  });
};

// Histórico persistido de faixas tocadas (apagado em logout/pânico)
export const loadHistory = () => {
  const list = readJson(HISTORY_KEY);
  if (!Array.isArray(list)) return [];
  const seen = new Set();
  const out = [];
  for (const t of list) {
    if (!t || typeof t.id !== "string" || !/^[\w-]{11}$/.test(t.id) || seen.has(t.id)) continue;
    seen.add(t.id);
    const track = {
      ...EMPTY_TRACK,
      title: "Sem título",
      artist: "Artista desconhecido",
      ...Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]]).filter(([k, v]) => isValidTrackField(k, v)))
    };
    const artists = cleanArtists(t.artists);
    const playedAt = typeof t.playedAt === "number" && Number.isFinite(t.playedAt) && t.playedAt > 0 ? t.playedAt : 0;
    // Posição em que a faixa parou na última audição (para o "Continuar de onde parou")
    const position = typeof t.position === "number" && Number.isFinite(t.position) && t.position > 0 ? Math.floor(t.position) : 0;
    out.push({
      ...(artists.length ? { ...track, artists } : track),
      ...(playedAt ? { playedAt } : {}),
      ...(position ? { position } : {})
    });
    if (out.length >= MAX_SAVED_HISTORY) break;
  }
  return out;
};

// Posição aproveitável para o "Continuar de onde parou": só vale no meio da faixa
// (depois de 30 s e antes de 95% da duração — no fim, a faixa já foi ouvida inteira)
export const resumePositionFrom = (item) => {
  if (!item || typeof item.position !== "number" || !Number.isFinite(item.position) || item.position <= 30) return 0;
  const duration = typeof item.duration === "number" && Number.isFinite(item.duration) ? item.duration : 0;
  if (duration > 0 && item.position >= duration * 0.95) return 0;
  return item.position;
};

export const saveHistory = (history) => {
  if (!Array.isArray(history)) return;
  writeJson(
    HISTORY_KEY,
    history.slice(0, MAX_SAVED_HISTORY).map((t) => ({
      ...Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]])),
      artists: cleanArtists(t.artists),
      ...(typeof t.playedAt === "number" && Number.isFinite(t.playedAt) ? { playedAt: t.playedAt } : {}),
      ...(typeof t.position === "number" && Number.isFinite(t.position) && t.position > 0 ? { position: Math.floor(t.position) } : {})
    }))
  );
};

// #53: cota de espaço dos downloads em GB (padrão 10; 0 = ilimitado), mesma validação do main
// (downloads.cjs setQuotaGB: 0–1024). Valor adulterado no localStorage cai no padrão.
export const QUOTA_GB_DEFAULT = 10;

export const loadQuotaGB = () => {
  const n = Number(readJson(DOWNLOADS_QUOTA_KEY));
  if (!Number.isFinite(n) || n < 0) return QUOTA_GB_DEFAULT;
  return Math.min(1024, Math.floor(n));
};

export const saveQuotaGB = (value) => {
  const n = Number(value);
  if (!Number.isFinite(n) || n < 0) return false;
  writeJson(DOWNLOADS_QUOTA_KEY, Math.min(1024, Math.floor(n)));
  return true;
};
