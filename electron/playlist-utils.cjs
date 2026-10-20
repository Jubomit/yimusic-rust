// Funções puras de cartões de playlist (testadas em tests/playlist-utils.test.cjs)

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

module.exports = { stripVl, dedupeCards };
