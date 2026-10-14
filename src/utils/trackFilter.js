// Busca e ordenação de listas de faixas (playlists, curtidas)

export const SORT_OPTIONS = [
  { key: "default", label: "Ordem original" },
  { key: "title-asc", label: "Título (A–Z)" },
  { key: "title-desc", label: "Título (Z–A)" },
  { key: "artist-asc", label: "Artista (A–Z)" },
  { key: "album-asc", label: "Álbum (A–Z)" },
  { key: "duration-asc", label: "Duração (menor)" },
  { key: "duration-desc", label: "Duração (maior)" },
];

// Minúsculas e sem acento: "Açaí" casa com "acai"
const normalize = (s) =>
  String(s || "")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase();

export const filterTracks = (tracks, query) => {
  const q = normalize(query).trim();
  if (!q) return tracks;
  return tracks.filter((t) => normalize(`${t.title} ${t.artist} ${t.album}`).includes(q));
};

const collator = new Intl.Collator("pt-BR", { sensitivity: "base", numeric: true });

const COMPARATORS = {
  "title-asc": (a, b) => collator.compare(a.title || "", b.title || ""),
  "title-desc": (a, b) => collator.compare(b.title || "", a.title || ""),
  "artist-asc": (a, b) => collator.compare(a.artist || "", b.artist || ""),
  "album-asc": (a, b) => collator.compare(a.album || "", b.album || ""),
  "duration-asc": (a, b) => (a.duration || 0) - (b.duration || 0),
  "duration-desc": (a, b) => (b.duration || 0) - (a.duration || 0),
};

// Cópia ordenada (Array.sort é estável)
export const sortTracks = (tracks, sortKey) => {
  const cmp = COMPARATORS[sortKey];
  return cmp ? [...tracks].sort(cmp) : tracks;
};
