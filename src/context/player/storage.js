import { EQUALIZER_PRESETS } from "../../data/mockData";
import { cleanArtists } from "../../utils/trackArtists";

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
export const DESKTOP_PREFS_KEY = "ytm_desktop_prefs";
export const LYRICS_OFFSETS_KEY = "ytm_lyrics_offsets";
export const SEARCH_HISTORY_KEY = "ytm_search_history";

const MAX_SAVED_QUEUE = 100;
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
export const loadPrefs = () => {
  const p = readJson(PREFS_KEY);
  const prefs = { volume: 0.8, muted: false, repeat: "all", shuffle: false, autoRadio: true, normalize: true, eqPreset: "flat", eqGains: [0, 0, 0, 0, 0] };
  if (!p || typeof p !== "object") return prefs;
  if (typeof p.autoRadio === "boolean") prefs.autoRadio = p.autoRadio;
  if (typeof p.normalize === "boolean") prefs.normalize = p.normalize;
  if (typeof p.volume === "number" && p.volume >= 0 && p.volume <= 1) prefs.volume = p.volume;
  if (typeof p.muted === "boolean") prefs.muted = p.muted;
  if (["off", "all", "one"].includes(p.repeat)) prefs.repeat = p.repeat;
  if (typeof p.shuffle === "boolean") prefs.shuffle = p.shuffle;
  if (Array.isArray(p.eqGains) && p.eqGains.length === 5 && p.eqGains.every((g) => Number.isFinite(g) && Math.abs(g) <= 24)) {
    prefs.eqGains = p.eqGains;
    prefs.eqPreset = p.eqPreset === "custom" || (typeof p.eqPreset === "string" && Object.hasOwn(EQUALIZER_PRESETS, p.eqPreset)) ? p.eqPreset : "custom";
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
