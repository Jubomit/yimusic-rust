"use strict";
// Funções puras da busca (ordem das faixas). Sem dependências do Electron: testadas em tests/search-utils.test.cjs

function normalizeQuery(s) {
  return String(s || "")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
}

// Palavras da busca sem pontuação ("Eazy-E" → "eazy", "e"; "|" e parênteses somem)
function queryTokens(s) {
  return normalizeQuery(s).replace(/[^\p{L}\p{N}]+/gu, " ").split(" ").filter(Boolean);
}

// Itens de uma busca filtrada (`songs`/`videos`, ou a 1ª seção com itens). Com "Você quis dizer" o
// YouTube põe uma ItemSection(DidYouMean) antes da MusicShelf: ler só `contents[0]` dava 0 resultados
function shelfItems(res, key) {
  if (Array.isArray(res?.[key]?.contents)) return res[key].contents;
  const shelf = (res?.contents || []).find((c) => c?.type === "MusicShelf" && Array.isArray(c.contents));
  return shelf?.contents || [];
}

function dedupeById(list) {
  const seen = new Set();
  return list.filter((t) => t && !seen.has(t.id) && seen.add(t.id));
}

// "Mostrando resultados para X": o YouTube trocou a busca (erro de digitação) e os resultados são de X.
// "Você quis dizer" (DidYouMean) não conta: ali os resultados ainda são da busca original
function correctedQuery(res) {
  for (const section of res?.contents || []) {
    for (const item of section?.contents || []) {
      if (item?.type !== "ShowingResultsFor") continue;
      const text = item.corrected_query?.text || "";
      return typeof text === "string" ? text.trim().slice(0, 200) : "";
    }
  }
  return "";
}

const VIDEO_ID_RE = /^[\w-]{11}$/;
const LINK_HOSTS = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"]);

// Link do YouTube/YouTube Music colado na busca → id do vídeo ("" se não for link de vídeo).
// Id solto só vale se não parecer palavra (tem dígito, "_" ou "-" e maiúscula e minúscula): "imagination" tem 11 letras
function videoIdFromQuery(query) {
  const q = String(query || "").trim();
  if (VIDEO_ID_RE.test(q)) return /[\d_-]/.test(q) && /[A-Z]/.test(q) && /[a-z]/.test(q) ? q : "";
  let url;
  try {
    url = new URL(/^https?:\/\//i.test(q) ? q : `https://${q}`);
  } catch {
    return "";
  }
  if (!LINK_HOSTS.has(url.hostname.toLowerCase())) return "";
  let id = "";
  if (url.hostname.toLowerCase() === "youtu.be") id = url.pathname.split("/")[1] || "";
  else if (url.pathname === "/watch") id = url.searchParams.get("v") || "";
  else {
    const m = url.pathname.match(/^\/(?:shorts|embed|live)\/([^/]+)/);
    id = m ? m[1] : "";
  }
  return VIDEO_ID_RE.test(id) ? id : "";
}

// Ordem de `tracks` na busca: vídeo com o título exatamente buscado; com 3+ palavras, faixas com todas
// elas no título/artista (título de vídeo quase sempre traz sufixo, "| D.Y.A", "(Official Video)", e
// nunca é idêntico: sem isso o vídeo certo ficava atrás de ~20 músicas que não batem); o "Melhor
// resultado" do próprio YouTube (`top`, acerta erro de digitação); depois as músicas e por fim os demais
// vídeos. `top` vem depois do texto porque, com a conta, o YouTube personaliza: para "Blinding Lights"
// sugeria um cover e para a busca do D.Y.A com erro, outra faixa do mesmo tema. `corrected`
// ("Mostrando resultados para") substitui a busca na comparação. Busca curta mantém as músicas primeiro.
function rankSearchTracks(query, songTracks, videoTracks, { top = null, corrected = "" } = {}) {
  const term = corrected || query;
  const wanted = new Set([normalizeQuery(query), normalizeQuery(term)]);
  const exact = videoTracks.filter((t) => t && wanted.has(normalizeQuery(t.title)));
  const tokens = queryTokens(term);
  const matchesAll = (t) => {
    if (!t) return false;
    const have = new Set(queryTokens(`${t.title} ${t.artist}`));
    return tokens.every((w) => have.has(w));
  };
  const strong = tokens.length >= 3 ? [...songTracks, ...videoTracks].filter(matchesAll) : [];
  // A cópia da lista traz mais dados (álbum) que o cartão do melhor resultado
  const best = top?.id ? [...songTracks, ...videoTracks].find((t) => t?.id === top.id) || top : null;
  return dedupeById([...exact, ...strong, best, ...songTracks, ...videoTracks]);
}

module.exports = { normalizeQuery, queryTokens, rankSearchTracks, shelfItems, correctedQuery, videoIdFromQuery };
