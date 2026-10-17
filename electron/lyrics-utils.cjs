// Funções puras de letras (normalização de busca, escolha de resultado, parse de LRC). Testadas em tests/lyrics-utils.test.cjs.

// Trechos entre ()/[] que só poluem a busca ("Official Video", "Remastered 2011", "feat. X"...)
const NOISE_RE = /official|video|audio|lyric|letra|remaster|visuali[sz]er|\bhd\b|\b4k\b|\blive\b|clipe|\bmv\b|\bexplicit\b/i;
const FEAT_PAREN_RE = /^\s*(?:feat\.?|ft\.|featuring|with)\s/i;

function cleanTitle(title) {
  const original = String(title || "").trim();
  let t = original.replace(/\s*[([]([^)\]]*)[)\]]/g, (m, inner) => (NOISE_RE.test(inner) || FEAT_PAREN_RE.test(inner) ? "" : m));
  // "Música - Remastered 2011", "Música - Radio Edit"
  t = t.replace(/\s+[-–—]\s+[^-–—]*\b(?:remaster(?:ed)?|single version|radio edit|mono|stereo|deluxe|version|edit)\b.*$/i, "");
  t = t.replace(/\s+(?:feat\.?|ft\.|featuring)\s+.*$/i, "");
  t = t.replace(/\s{2,}/g, " ").trim();
  return t || original;
}

function primaryArtist(artist) {
  const original = String(artist || "").trim();
  const first = original.split(/\s*(?:[,;&]|\s+x\s+|\s+vs\.?\s+|\s+(?:feat\.?|ft\.|featuring)\s+)\s*/i)[0].trim();
  return first || original;
}

// Dos resultados de /api/search, escolhe o de duração mais próxima (tolerância 5 s; sem duração conhecida não filtra).
// Prefere letra sincronizada; só cai para texto simples se nenhuma sincronizada servir.
function pickLyricsResult(results, duration) {
  if (!Array.isArray(results)) return null;
  const diff = (r) => (duration && r.duration ? Math.abs(r.duration - duration) : 0);
  const near = results.filter((r) => r && typeof r === "object" && diff(r) <= 5);
  const best = (list) => list.slice().sort((a, b) => diff(a) - diff(b))[0] || null;
  return best(near.filter((r) => r.syncedLyrics)) || best(near.filter((r) => r.plainLyrics));
}

// Teto de entrada/saída: a letra vem de um serviço de terceiros (LRCLIB aceita envios da comunidade)
const LRC_MAX_CHARS = 512 * 1024;
const LRC_MAX_LINES = 5000;

function parseLrc(lrc) {
  const text = String(lrc || "").slice(0, LRC_MAX_CHARS);
  // [offset:+/-ms]: positivo = letra aparece mais cedo. `[ \t]*` e não `\s*`: com a flag m, `\s*` engole as
  // quebras de linha e uma sequência de linhas em branco custava O(n²).
  const off = text.match(/^[ \t]*\[offset:\s*([+-]?\d+)\s*\]/im);
  const offset = off ? Number(off[1]) / 1000 : 0;
  const lines = [];
  for (const raw of text.split(/\r?\n/)) {
    if (lines.length >= LRC_MAX_LINES) break;
    // Uma linha pode ter vários carimbos: "[00:10.00][00:50.00]refrão"
    const m = raw.match(/^((?:\[\d+:\d+(?:\.\d+)?\])+)(.*)$/);
    if (!m) continue;
    const lineText = m[2].trim() || "♪";
    for (const [, min, sec] of m[1].matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)) {
      const time = Math.max(0, Number(min) * 60 + Number(sec) - offset);
      lines.push({ time: Math.round(time * 100) / 100, text: lineText });
    }
  }
  return lines.sort((a, b) => a.time - b.time);
}

module.exports = { cleanTitle, primaryArtist, pickLyricsResult, parseLrc };
