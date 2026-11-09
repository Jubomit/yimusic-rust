// Testes do embaralhamento da fila a partir do índice atual (botão "Embaralhar" da drawer).
// Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

test("shuffleQueueFrom: começo intacto até a faixa atual, resto embaralhado", async () => {
  const { shuffleQueueFrom } = await load("src/utils/shuffle.js");
  const list = ["a", "b", "c", "d", "e"];
  const out = shuffleQueueFrom(list, 1);
  // A atual continua no mesmo lugar e o que já tocou não muda de ordem
  assert.deepEqual(out.slice(0, 2), ["a", "b"]);
  // O resto é permutação das mesmas faixas (nada se perde nem se duplica)
  assert.deepEqual(out.slice(2).sort(), ["c", "d", "e"]);
  assert.deepEqual([...out].sort(), [...list].sort());
});

test("shuffleQueueFrom: a faixa atual nunca sai do índice dado", async () => {
  const { shuffleQueueFrom } = await load("src/utils/shuffle.js");
  for (let i = 0; i < 20; i++) {
    const list = ["a", "b", "c", "d"];
    const out = shuffleQueueFrom(list, 2);
    assert.equal(out[2], "c");
    assert.deepEqual(out.slice(0, 2), ["a", "b"]);
  }
});

test("shuffleQueueFrom: fila de uma faixa e fila vazia não mudam", async () => {
  const { shuffleQueueFrom } = await load("src/utils/shuffle.js");
  assert.deepEqual(shuffleQueueFrom(["a"], 0), ["a"]);
  assert.deepEqual(shuffleQueueFrom([], 0), []);
});

test("shuffleQueueFrom: resto de uma faixa só fica no lugar; índice fora dos limites é guardado", async () => {
  const { shuffleQueueFrom } = await load("src/utils/shuffle.js");
  assert.deepEqual(shuffleQueueFrom(["a", "b"], 1), ["a", "b"]);
  // Índice além do fim: vale o último (tudo antes fica intacto)
  assert.deepEqual(shuffleQueueFrom(["a", "b", "c"], 99).slice(0, 3), ["a", "b", "c"]);
  // Índice negativo: embaralha a fila inteira (permutação)
  const out = shuffleQueueFrom(["a", "b", "c"], -5);
  assert.deepEqual(out.sort(), ["a", "b", "c"]);
});
