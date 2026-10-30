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

// Ordem de `tracks` na busca: vídeo com o título exatamente buscado; com 3+ palavras, faixas com todas
// elas no título/artista (título de vídeo quase sempre traz sufixo, "| D.Y.A", "(Official Video)", e
// nunca é idêntico: sem isso o vídeo certo ficava atrás de ~20 músicas que não batem); depois as
// músicas e por fim os demais vídeos. Busca curta mantém as músicas primeiro.
function rankSearchTracks(query, songTracks, videoTracks) {
  const wanted = normalizeQuery(query);
  const exact = videoTracks.filter((t) => t && normalizeQuery(t.title) === wanted);
  const tokens = queryTokens(query);
  const matchesAll = (t) => {
    if (!t) return false;
    const have = new Set(queryTokens(`${t.title} ${t.artist}`));
    return tokens.every((w) => have.has(w));
  };
  const strong = tokens.length >= 3 ? [...songTracks, ...videoTracks].filter(matchesAll) : [];
  return dedupeById([...exact, ...strong, ...songTracks, ...videoTracks]);
}

module.exports = { normalizeQuery, queryTokens, rankSearchTracks, shelfItems };
