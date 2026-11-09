// Testes da cota de espaço com LRU dos Downloads Offline (#53). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");
const { planQuotaEviction } = require("../electron/downloads-utils.cjs");

const t = (id, bytes, downloadedAt) => ({ id, bytes, downloadedAt });

test("planQuotaEviction: dentro da cota não remove nada; cota 0 = ilimitado", () => {
  const tracks = [t("a", 100, 1), t("b", 100, 2)];
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 250 }), []);
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 200 }), []);
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 0 }), []);
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: -1 }), []);
});

test("planQuotaEviction: remove as mais antigas por downloadedAt até caber", () => {
  const tracks = [t("a", 100, 1), t("b", 100, 2), t("c", 100, 3)];
  // total 300, cota 250: sai a mais antiga (a) → 200 <= 250
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 250 }), ["a"]);
  // cota 120: saem a e b (200 > 120; 100 <= 120 para)
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 120 }), ["a", "b"]);
});

test("planQuotaEviction: nunca remove as protegidas (tocando offline agora / em download)", () => {
  const tracks = [t("a", 100, 1), t("b", 100, 2), t("c", 100, 3)];
  // A protegida é a mais antiga: sai a próxima mais antiga
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 250, protectedIds: ["a"] }), ["b"]);
  // Nem removendo tudo que é removível cabe (cota 50): melhor esforço, só as não protegidas saem
  assert.deepEqual(planQuotaEviction({ tracks, quotaBytes: 50, protectedIds: ["a"] }), ["b", "c"]);
});

test("planQuotaEviction: entradas inválidas e empate de downloadedAt (desempata pelo id)", () => {
  assert.deepEqual(planQuotaEviction(null), []);
  assert.deepEqual(planQuotaEviction({ tracks: [null, t("a", 100, 1)], quotaBytes: 50 }), ["a"]);
  assert.deepEqual(planQuotaEviction({ tracks: [t("b", 100, 1), t("a", 100, 1)], quotaBytes: 150 }), ["a"]);
});
