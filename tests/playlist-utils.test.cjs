const test = require("node:test");
const assert = require("node:assert/strict");
const { stripVl, dedupeCards } = require("../electron/playlist-utils.cjs");

test("stripVl: tira só o prefixo VL", () => {
  assert.equal(stripVl("VLPLabc"), "PLabc");
  assert.equal(stripVl("PLabc"), "PLabc");
  assert.equal(stripVl("PLVLabc"), "PLVLabc");
});

test("dedupeCards: mesma playlist com e sem VL vira uma só (a primeira)", () => {
  const out = dedupeCards([
    { id: "PLx", browseId: "VLPLx", title: "A" },
    { id: "PLy", browseId: "VLPLy", title: "B" },
    { id: "VLPLx", browseId: "VLPLx", title: "A de novo" }
  ]);
  assert.deepEqual(out.map((c) => c.title), ["A", "B"]);
});

test("dedupeCards: títulos iguais com ids diferentes continuam (são playlists distintas)", () => {
  const out = dedupeCards([
    { id: "PL1", title: "musica" },
    { id: "PL2", title: "musica" }
  ]);
  assert.equal(out.length, 2);
});

test("dedupeCards: ignora nulos, itens sem id e entrada ausente", () => {
  assert.deepEqual(dedupeCards([null, {}, { id: "" }, { id: "PLz" }]).map((c) => c.id), ["PLz"]);
  assert.deepEqual(dedupeCards(undefined), []);
});
