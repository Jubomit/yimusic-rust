// Testes das ordenações novas do trackFilter (#40). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

const T = (id, artist, artists, addedAt) => ({ id, artist, ...(artists ? { artists } : {}), ...(addedAt ? { addedAt } : {}) });

test("added-desc: mais recente primeiro; sem addedAt vai para o fim", async () => {
  const { sortTracks, SORT_OPTIONS } = await load("src/utils/trackFilter.js");
  assert.ok(SORT_OPTIONS.some((o) => o.key === "added-desc"));
  const list = [T("a", "X", null, 100), T("b", "Y", null, 300), T("c", "Z", null), T("d", "W", null, 200)];
  assert.deepEqual(
    sortTracks(list, "added-desc").map((t) => t.id),
    ["b", "d", "a", "c"]
  );
});

test("added-desc: não muta a lista original", async () => {
  const { sortTracks } = await load("src/utils/trackFilter.js");
  const list = [T("a", "X", null, 100), T("b", "Y", null, 300)];
  sortTracks(list, "added-desc");
  assert.deepEqual(list.map((t) => t.id), ["a", "b"]);
});

test("artist-groups: agrupa pelo 1º artista com collator pt-BR; sem artista vai por 'artist'", async () => {
  const { sortTracks, SORT_OPTIONS } = await load("src/utils/trackFilter.js");
  assert.ok(SORT_OPTIONS.some((o) => o.key === "artist-groups"));
  const list = [
    T("a", "Zé Ramalho", null, 0),
    T("b", "Alceu Valença", [{ name: "Alceu Valença" }], 0),
    T("c", "Caetano", [{ name: "Caetano Veloso" }, { name: "Bethânia" }], 0)
  ];
  assert.deepEqual(
    sortTracks(list, "artist-groups").map((t) => t.id),
    ["b", "c", "a"]
  );
});

test("sortTracks: chave desconhecida devolve a lista como está", async () => {
  const { sortTracks } = await load("src/utils/trackFilter.js");
  const list = [T("a", "X"), T("b", "Y")];
  assert.equal(sortTracks(list, "não-existe"), list);
});
