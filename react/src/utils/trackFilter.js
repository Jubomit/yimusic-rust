// Busca e ordenação de listas de faixas (playlists, curtidas)

export const SORT_OPTIONS = [
  { key: "default", label: "Ordem original" },
  { key: "added-desc", label: "Adicionadas (recentes)" },
  { key: "title-asc", label: "Título (A–Z)" },
  { key: "title-desc", label: "Título (Z–A)" },
  { key: "artist-asc", label: "Artista (A–Z)" },
  { key: "artist-groups", label: "Artista (agrupado)" },
  { key: "album-asc", label: "Álbum (A–Z)" },
  { key: "duration-asc", label: "Duração (menor)" },
  { key: "duration-desc", label: "Duração (maior)" },
];

// Minúsculas e sem acento: "Açaí" casa com "acai"
export const normalize = (s) =>
  String(s || "")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase();

// Cada palavra da busca precisa aparecer (em qualquer ordem): "adele hello" acha "Hello" de Adele
export const filterTracks = (tracks, query) => {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  if (!words.length) return tracks;
  return tracks.filter((t) => {
    const hay = normalize(`${t.title} ${t.artist} ${t.album}`);
    return words.every((w) => hay.includes(w));
  });
};

const collator = new Intl.Collator("pt-BR", { sensitivity: "base", numeric: true });

// "Adicionadas (recentes)": usa addedAt (epoch em ms) da faixa. O backend
// (electron/ytmusic.cjs, playlist()) preenche com o voteSortValue nas playlists
// do usuário (^PL). Sem addedAt (ex.: curtidas "LM", que já vêm do mais novo
// para o mais antigo) a ordem original é mantida (sort estável).
const addedTime = (t) => {
  const v = Number(t?.addedAt);
  return Number.isFinite(v) ? v : 0;
};

// "Artista (agrupado)": agrupa pela faixa do 1º artista (artists[0].name quando
// existe, senão o texto junto "artist") e ordena os grupos pelo collator pt-BR;
// dentro do mesmo artista vale a ordem original (o sort do Array é estável).
const firstArtist = (t) => t?.artists?.[0]?.name || t?.artist || "";

const COMPARATORS = {
  "title-asc": (a, b) => collator.compare(a.title || "", b.title || ""),
  "title-desc": (a, b) => collator.compare(b.title || "", a.title || ""),
  "artist-asc": (a, b) => collator.compare(a.artist || "", b.artist || ""),
  "album-asc": (a, b) => collator.compare(a.album || "", b.album || ""),
  "duration-asc": (a, b) => (a.duration || 0) - (b.duration || 0),
  "duration-desc": (a, b) => (b.duration || 0) - (a.duration || 0),
  "added-desc": (a, b) => addedTime(b) - addedTime(a),
  "artist-groups": (a, b) => collator.compare(firstArtist(a), firstArtist(b)),
};

// Cópia ordenada (Array.sort é estável)
export const sortTracks = (tracks, sortKey) => {
  const cmp = COMPARATORS[sortKey];
  return cmp ? [...tracks].sort(cmp) : tracks;
};
