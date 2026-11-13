// Ponte com o YouTube Music (processo principal via window.electronAPI.ytm).
// Os dados já chegam normalizados: faixas { id, title, artist, album, duration, cover, ... }.

export const isYtmAvailable = () => typeof window !== "undefined" && !!window.electronAPI?.ytm;

export const SESSION_LOST_EVENT = "ytm:session-lost";

async function call(method, ...args) {
  if (!isYtmAvailable()) {
    throw new Error("O YouTube Music só está disponível no app desktop (Electron).");
  }
  const res = await window.electronAPI.ytm[method](...args);
  if (!res?.success) {
    const err = new Error(res?.error || "Falha ao carregar dados do YouTube Music.");
    err.offline = !!res?.offline;
    err.revoked = !!res?.revoked;
    err.needsCookie = !!res?.needsCookie;
    err.signedOut = !!res?.signedOut;
    // Sessão perdida no meio do uso: o useAccount leva o usuário de volta ao login
    if (err.signedOut || err.revoked) window.dispatchEvent(new CustomEvent(SESSION_LOST_EVENT, { detail: { message: err.message } }));
    err.duplicate = !!res?.duplicate;
    err.version = !!res?.version;
    err.existingTitle = res?.existingTitle || "";
    throw err;
  }
  return res.data;
}

export const ytm = {
  search: (q) => call("search", q),
  home: () => call("home"),
  library: () => call("library"),
  liked: () => call("liked"),
  playlist: (id) => call("playlist", id),
  album: (id) => call("album", id),
  // Perfil do artista: { id, name, description, cover, tracks (todas, até onde o YouTube Music lista), sections: [{title, tracks, playlists}] }
  artist: (id) => call("artist", id),
  related: (id) => call("related", id),
  like: (id, like) => call("like", id, like),
  addToPlaylist: (playlistId, videoId, force = false) => call("addToPlaylist", playlistId, videoId, force),
  // Remove uma cópia (setVideoId; sem ele, a última cópia da faixa)
  removeFromPlaylist: (playlistId, videoId, setVideoId) => call("removeFromPlaylist", playlistId, videoId, setVideoId),
  // Troca uma cópia por outra faixa na mesma posição: { oldSetVideoId, newSetVideoId, ... } (para o "Desfazer")
  replaceInPlaylist: (playlistId, oldVideoId, oldSetVideoId, newVideoId, force = false) =>
    call("replaceInPlaylist", playlistId, oldVideoId, oldSetVideoId, newVideoId, force),
  // Tira as cópias repetidas da playlist: { removed }
  removeDuplicates: (playlistId) => call("removeDuplicates", playlistId),
  // Renomeia e/ou altera a descrição de uma playlist do usuário
  updatePlaylist: (playlistId, fields) => call("updatePlaylist", playlistId, fields),
  // Apaga uma playlist criada pelo usuário
  deletePlaylist: (playlistId) => call("deletePlaylist", playlistId),
  // Playlist nova (privada) já com uma faixa ou lista de videoIds: { playlistId, title }
  createPlaylist: (title, videoIdOrIds) => call("createPlaylist", title, videoIdOrIds),
  lyrics: (track) =>
    call("lyrics", { id: track.id, title: track.title, artist: track.artist, album: track.album, duration: track.duration }),
  // { color, secondaryColor } em hex, extraídas da capa (processo main)
  coverColor: coverColorCached
};

// Cores de capa são imutáveis por URL: cache módulo + dedup de chamadas em voo
// evita refazer o IPC a cada mount de useCoverTheme/useHeroAccent.
const coverColorCache = new Map();
function coverColorCached(url) {
  if (!url) return Promise.resolve(undefined);
  let p = coverColorCache.get(url);
  if (!p) {
    if (coverColorCache.size > 1000) coverColorCache.clear();
    p = call("coverColor", url);
    p.catch(() => coverColorCache.delete(url)); // falha não fica em cache
    coverColorCache.set(url, p);
  }
  return p;
}
