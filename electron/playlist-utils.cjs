// Funções puras de playlists (testadas em tests/playlist-utils.test.cjs)

// Mesma playlist chega com `VLPL…` (MusicTwoRowItem) ou `PL…` (GridPlaylist): a identidade é o `id` já sem o `VL`
const stripVl = (id) => String(id).replace(/^VL/, "");

// Remove cartões repetidos pelo `id` normalizado (nunca pelo browseId cru nem pelo título: duas playlists
// diferentes podem ter o mesmo nome)
function dedupeCards(list) {
  const seen = new Set();
  return (list || []).filter((c) => {
    if (!c || !c.id) return false;
    const key = stripVl(c.id);
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

const VIDEO_ID_RE = /^[\w-]{11}$/;
const SET_VIDEO_ID_RE = /^[\w-]{1,64}$/;

// Ação "Remover da playlist" do menu de um item: só vem em playlist do próprio usuário e traz o setVideoId
// (id da cópia: a mesma faixa pode estar 2x) e o removedVideoId. Busca em profundidade limitada no payload do menu.
function findRemoveAction(payloads, depth = 0) {
  if (!payloads || typeof payloads !== "object" || depth > 6) return null;
  if (Array.isArray(payloads)) {
    for (const p of payloads) {
      const hit = findRemoveAction(p, depth + 1);
      if (hit) return hit;
    }
    return null;
  }
  if (payloads.action === "ACTION_REMOVE_VIDEO" && SET_VIDEO_ID_RE.test(String(payloads.setVideoId || ""))) {
    return { setVideoId: payloads.setVideoId, removedVideoId: VIDEO_ID_RE.test(payloads.removedVideoId || "") ? payloads.removedVideoId : null };
  }
  for (const v of Object.values(payloads)) {
    const hit = findRemoveAction(v, depth + 1);
    if (hit) return hit;
  }
  return null;
}

// Itens da playlist ({track, setVideoId}) → faixas únicas (fila não aceita id repetido), cada uma com todas as
// cópias em `setVideoIds` (ordem da playlist) e `copies`. `duplicates` = cópias extras no total.
// O YouTube Music mostra o videoclipe adicionado como a versão "música" (mesmo id): conta como cópia também.
function groupPlaylistItems(entries) {
  const byId = new Map();
  for (const e of entries || []) {
    const t = e?.track;
    if (!t || !t.id) continue;
    let g = byId.get(t.id);
    if (!g) {
      g = { ...t, setVideoIds: [] };
      byId.set(t.id, g);
    }
    if (e.setVideoId) g.setVideoIds.push(e.setVideoId);
  }
  const tracks = [...byId.values()].map((t) => ({ ...t, copies: Math.max(1, t.setVideoIds.length) }));
  const duplicates = tracks.reduce((n, t) => n + (t.copies - 1), 0);
  return { tracks, duplicates };
}

// Ids de versões da mesma música vindos do "A seguir" (PlaylistPanelVideoWrapper: primary + counterpart,
// ex. versão "música" × videoclipe). Só vale se o grupo contém o próprio videoId.
function versionIdsFromUpNext(first, videoId) {
  if (!first) return [];
  const ids = [first.primary?.video_id, first.video_id, ...(first.counterpart || []).map((c) => c?.video_id)].filter(
    (id) => typeof id === "string" && VIDEO_ID_RE.test(id)
  );
  if (!ids.includes(videoId)) return [];
  return [...new Set(ids)].filter((id) => id !== videoId);
}

// Faixa já na playlist? exact = mesmo id; version = outra versão da mesma música (contraparte)
function findDuplicate(tracks, videoId, versionIds = []) {
  const list = tracks || [];
  const exact = list.find((t) => t && t.id === videoId);
  if (exact) return { kind: "exact", track: exact };
  const versions = new Set(versionIds);
  const version = list.find((t) => t && versions.has(t.id));
  return version ? { kind: "version", track: version } : null;
}

// Resposta de /browse/edit_playlist (medido em 2026-10-21): STATUS_SUCCEEDED = aplicado; STATUS_FAILED = recusado
// (com DEDUPE_OPTION_CHECK é o caso da faixa repetida). Sem status não dá para saber: "unknown" (quem chama confere lendo).
// Não procurar texto no corpo: o sucesso também traz "confirmDialogRenderer" em frameworkUpdates.
function interpretEditResponse(res) {
  if (!res || res.success === false) return "failed";
  const status = res.data?.status;
  if (status === "STATUS_SUCCEEDED") return "ok";
  if (status === "STATUS_FAILED") return "failed";
  return "unknown";
}

// setVideoId da cópia que o ADD acabou de criar: vem em `playlistEditResults[].playlistEditVideoAddedResultData`
// (formato do ytmusicapi). null = a resposta não trouxe (quem chama relê a playlist)
function setVideoIdFromAddResponse(data, videoId) {
  const results = Array.isArray(data?.playlistEditResults) ? data.playlistEditResults : [];
  for (const r of results) {
    const added = r?.playlistEditVideoAddedResultData;
    if (added && added.videoId === videoId && SET_VIDEO_ID_RE.test(String(added.setVideoId || ""))) return added.setVideoId;
  }
  return null;
}

// Substituir = a faixa nova (já adicionada, no fim ou no topo) vai para antes da antiga, que sai. Um pedido só:
// a posição da antiga é o ponto de referência, então o move vem antes do remove
function buildReplaceActions({ newSetVideoId, oldSetVideoId, oldVideoId }) {
  return [
    { action: "ACTION_MOVE_VIDEO_BEFORE", setVideoId: newSetVideoId, movedSetVideoIdSuccessor: oldSetVideoId },
    { action: "ACTION_REMOVE_VIDEO", setVideoId: oldSetVideoId, removedVideoId: oldVideoId }
  ];
}

// Resposta crua da playlist (JSON em texto) → setVideoId → voteSortValue. Medido em 2026-10-21: voteSortValue é o
// horário (unix, s) em que a cópia entrou; a ordem exibida não serve (em algumas playlists a faixa nova entra no topo)
function parseAddedTimes(text) {
  const out = new Map();
  for (const m of String(text || "").matchAll(/"playlistItemData":\{([^{}]*)\}/g)) {
    const set = /"playlistSetVideoId":"([\w-]{1,64})"/.exec(m[1])?.[1];
    const vote = Number(/"voteSortValue":"?(\d{1,15})"?/.exec(m[1])?.[1]);
    if (set && Number.isFinite(vote)) out.set(set, vote);
  }
  return out;
}

// Token da próxima página na resposta crua (continuationCommand ou nextContinuationData)
function findContinuationToken(text) {
  const s = String(text || "");
  return (
    /"continuationCommand":\{"token":"([^"]{1,2000})"/.exec(s)?.[1] ||
    /"nextContinuationData":\{"continuation":"([^"]{1,2000})"/.exec(s)?.[1] ||
    null
  );
}

// Cópias a tirar de uma faixa repetida: fica a mais antiga (menor voteSortValue). Sem o horário de todas, fica a
// primeira da lista (não dá para saber qual é a original)
function copiesToRemove(setVideoIds, addedAt) {
  const list = setVideoIds || [];
  if (list.length < 2) return [];
  const times = list.map((s) => addedAt?.get(s));
  let keep = list[0];
  if (times.every((t) => Number.isFinite(t))) keep = list[times.indexOf(Math.min(...times))];
  return list.filter((s) => s !== keep);
}

module.exports = {
  stripVl,
  parseAddedTimes,
  findContinuationToken,
  copiesToRemove,
  dedupeCards,
  findRemoveAction,
  groupPlaylistItems,
  versionIdsFromUpNext,
  findDuplicate,
  interpretEditResponse,
  setVideoIdFromAddResponse,
  buildReplaceActions,
  SET_VIDEO_ID_RE
};
