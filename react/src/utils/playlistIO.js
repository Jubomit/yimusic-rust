// Import/export de playlists em arquivo: M3U (.m3u8) e JSON.
// Formatos:
// - M3U: cabeçalho "#EXTM3U", uma faixa por par de linhas
//     #EXTINF:<segundos>,<Artista> - <Título>
//     https://music.youtube.com/watch?v=<videoId>
//   (opcional "#PLAYLIST:<nome>" na 2ª linha, lido na importação)
// - JSON: { version: 1, title, tracks: [{ id, title, artist, duration }] }
// Tudo pura (sem DOM): testável em tests/playlist-io.test.cjs.

// videoId do YouTube Music: 11 caracteres de [\w-]
const VIDEO_ID_RE = /^[\w-]{11}$/;

// Extrai o videoId de URLs conhecidas do YouTube (watch?v=, youtu.be/, shorts/,
// embed/, live/) — tolerante: linha sem URL conhecida pode trazer o id solto.
const URL_ID_RE = /(?:watch\?v=|youtu\.be\/|shorts\/|embed\/|live\/)([\w-]{11})/;

const idsFromTracks = (tracks) => {
  const out = [];
  const seen = new Set();
  for (const t of Array.isArray(tracks) ? tracks : []) {
    const id = typeof t === "string" ? t : t?.id || t?.videoId;
    if (typeof id === "string" && VIDEO_ID_RE.test(id) && !seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  }
  return out;
};

// Lista de faixas → texto M3U (duração em segundos; sem duração, -1)
export const toM3U = (tracks, title = "") => {
  const lines = ["#EXTM3U"];
  if (title) lines.push(`#PLAYLIST:${title}`);
  for (const t of Array.isArray(tracks) ? tracks : []) {
    const dur = Number.isFinite(t?.duration) ? Math.max(-1, Math.round(t.duration)) : -1;
    const label = [t?.artist || "", t?.title || ""].filter(Boolean).join(" - ") || "Desconhecida";
    lines.push(`#EXTINF:${dur},${label}`);
    lines.push(`https://music.youtube.com/watch?v=${t?.id || ""}`);
  }
  return lines.join("\n") + "\n";
};

// Texto M3U → { title, ids }: ignora linhas desconhecidas, aceita youtu.be/shorts
// e id solto; ids repetidos são descartados. Nunca lança.
export const parseM3U = (text) => {
  let title = "";
  const seen = new Set();
  const ids = [];
  for (const rawLine of String(text || "").split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      if (line.startsWith("#PLAYLIST:")) title = line.slice("#PLAYLIST:".length).trim();
      continue;
    }
    const fromUrl = line.match(URL_ID_RE);
    const id = fromUrl ? fromUrl[1] : line;
    if (VIDEO_ID_RE.test(id) && !seen.has(id)) {
      seen.add(id);
      ids.push(id);
    }
  }
  return { title, ids };
};

// Lista de faixas + título → objeto serializável (formato do export .json)
export const toJSON = (tracks, title = "") => ({
  version: 1,
  title,
  tracks: (Array.isArray(tracks) ? tracks : []).map((t) => ({
    id: t?.id || "",
    title: t?.title || "",
    artist: t?.artist || "",
    duration: Number.isFinite(t?.duration) ? t.duration : null,
  })),
});

// Texto JSON → { title, ids }: aceita o formato do export (ou um array solto de
// faixas); ignora faixas sem id válido. Lança só se o JSON for inválido.
export const parseJSON = (text) => {
  const data = JSON.parse(text);
  const tracks = Array.isArray(data) ? data : data?.tracks;
  return { title: (Array.isArray(data) ? "" : data?.title) || "", ids: idsFromTracks(tracks) };
};

// Download do texto como arquivo (só no renderer: Blob + <a download>)
export const downloadText = (filename, text, mime = "text/plain") => {
  const url = URL.createObjectURL(new Blob([text], { type: `${mime};charset=utf-8` }));
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
};

// Nome de arquivo seguro para o export (título da playlist)
export const safeFileName = (title, ext) =>
  `${(String(title || "playlist").replace(/[\\/:*?"<>|]+/g, "").trim() || "playlist").slice(0, 80)}.${ext}`;
