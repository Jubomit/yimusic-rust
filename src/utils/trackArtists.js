// Lista de artistas da faixa ({name, id}) vinda do localStorage: aceita só o formato que o main gera
// (id vazio ou de canal), para um valor editado não virar link para outro lugar nem derrubar a renderização
const CHANNEL_ID_RE = /^UC[\w-]{22}$/;

export const MAX_TRACK_ARTISTS = 10;

export function cleanArtists(value) {
  if (!Array.isArray(value)) return [];
  return value
    .filter((a) => a && typeof a.name === "string" && a.name.trim() && a.name.length <= 200)
    .slice(0, MAX_TRACK_ARTISTS)
    .map((a) => ({ name: a.name, id: typeof a.id === "string" && CHANNEL_ID_RE.test(a.id) ? a.id : "" }));
}
