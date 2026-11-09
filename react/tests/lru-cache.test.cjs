// Testes da poda LRU do cache de respostas (useYtm). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

const TTL = 5 * 60 * 1000;
const makeMap = (entries) => new Map(entries.map(([k, at]) => [k, { at }]));

test("pruneLruCache: remove entradas expiradas", async () => {
  const { pruneLruCache } = await load("src/utils/lruCache.js");
  const cache = makeMap([["a", 1000], ["b", 2000]]);
  pruneLruCache(cache, 1000 + TTL, TTL, 50);
  assert.deepEqual([...cache.keys()], ["b"]);
});

test("pruneLruCache: acima do teto, sai o mais antigo primeiro", async () => {
  const { pruneLruCache } = await load("src/utils/lruCache.js");
  const cache = makeMap([["a", 100], ["b", 300], ["c", 200]]);
  pruneLruCache(cache, 1000, TTL, 2);
  assert.deepEqual([...cache.keys()].sort(), ["b", "c"]);
});

test("pruneLruCache: entrada inválida conta como expirada; teto 0 esvazia", async () => {
  const { pruneLruCache } = await load("src/utils/lruCache.js");
  const cache = new Map([["a", { data: 1 }], ["b", { at: "x" }], ["c", { at: 5 }]]);
  pruneLruCache(cache, 1000, 100, 0);
  assert.equal(cache.size, 0);
});

test("pruneLruCache: dentro do limite e válido, não mexe em nada", async () => {
  const { pruneLruCache } = await load("src/utils/lruCache.js");
  const cache = makeMap([["a", 100], ["b", 200]]);
  pruneLruCache(cache, 300, TTL, 50);
  assert.deepEqual([...cache.keys()].sort(), ["a", "b"]);
});
