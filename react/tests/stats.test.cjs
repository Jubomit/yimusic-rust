// Testes das estatísticas de escuta (stats.js): streak de dias (#60), agregação
// do gráfico por dia (#58) e data relativa do histórico. Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

// Datas fixas (horário local): "agora" = 09/11/2026, domingo, 15:00
const NOW = new Date(2026, 10, 9, 15, 0, 0).getTime();
const at = (day, hour, min = 0) => new Date(2026, 10, day, hour, min, 0).getTime();

test("listeningStreak: dias consecutivos terminando hoje", async () => {
  const { listeningStreak } = await load("src/utils/stats.js");
  const items = [
    { playedAt: at(9, 10) }, // hoje
    { playedAt: at(9, 11) }, // hoje (2ª faixa não soma dia)
    { playedAt: at(8, 22) }, // ontem
    { playedAt: at(7, 9) } // anteontem
  ];
  assert.equal(listeningStreak(items, NOW), 3);
});

test("listeningStreak: termina ontem quando hoje ainda não tem faixa", async () => {
  const { listeningStreak } = await load("src/utils/stats.js");
  assert.equal(listeningStreak([{ playedAt: at(8, 22) }, { playedAt: at(7, 9) }], NOW), 2);
  // Só ontem: streak de 1
  assert.equal(listeningStreak([{ playedAt: at(8, 10) }], NOW), 1);
});

test("listeningStreak: lacuna quebra a sequência", async () => {
  const { listeningStreak } = await load("src/utils/stats.js");
  const items = [
    { playedAt: at(9, 10) }, // hoje
    { playedAt: at(8, 22) }, // ontem
    // lacuna: dia 7 sem faixa
    { playedAt: at(6, 9) },
    { playedAt: at(5, 9) }
  ];
  assert.equal(listeningStreak(items, NOW), 2);
});

test("listeningStreak: sem hoje nem ontem, vazio ou inválido = 0", async () => {
  const { listeningStreak } = await load("src/utils/stats.js");
  assert.equal(listeningStreak([{ playedAt: at(7, 9) }, { playedAt: at(6, 9) }], NOW), 0);
  assert.equal(listeningStreak([], NOW), 0);
  assert.equal(listeningStreak(undefined, NOW), 0);
  // playedAt inválido (0, texto, ausente) é ignorado
  assert.equal(listeningStreak([{ playedAt: 0 }, { playedAt: "x" }, { id: "abcdefghijk" }], NOW), 0);
});

test("listeningByDay: agrega 7 dias, zera os sem faixa e ignora o que está fora", async () => {
  const { listeningByDay } = await load("src/utils/stats.js");
  const items = [
    { playedAt: at(9, 10) },
    { playedAt: at(9, 11) },
    { playedAt: at(8, 22) },
    { playedAt: at(1, 9) } // 8 dias atrás: fora da janela de 7
  ];
  const series = listeningByDay(items, 7, NOW);
  assert.equal(series.length, 7);
  assert.equal(series[6].count, 2); // hoje
  assert.equal(series[5].count, 1); // ontem
  assert.equal(series[0].count, 0); // 3/11
  // Somatório = total no período (legenda)
  assert.equal(series.reduce((acc, d) => acc + d.count, 0), 3);
  // Rótulo dd/mm do último dia
  assert.equal(series[6].label, "09/11");
});

test("listeningByDay: janela de 30 dias inclui o dia 1 e ignora playedAt inválido", async () => {
  const { listeningByDay, totalInRange } = await load("src/utils/stats.js");
  const items = [
    { playedAt: at(9, 10) },
    { playedAt: at(1, 9) },
    { playedAt: 0 },
    { id: "abcdefghijk" }
  ];
  const series = listeningByDay(items, 30, NOW);
  assert.equal(series.length, 30);
  assert.equal(totalInRange(series), 2);
  // Fora da lista de janelas válidas: cai no padrão de 7
  assert.equal(listeningByDay(items, 365, NOW).length, 7);
});

test("formatPlayedAt: hoje, ontem e datas antigas (com ano só quando difere)", async () => {
  const { formatPlayedAt } = await load("src/utils/stats.js");
  assert.equal(formatPlayedAt(at(9, 14, 32), NOW), "hoje às 14:32");
  assert.equal(formatPlayedAt(at(8, 9, 5), NOW), "ontem às 09:05");
  assert.equal(formatPlayedAt(at(3, 8), NOW), "03/11 às 08:00");
  assert.equal(formatPlayedAt(new Date(2025, 4, 2, 7, 5).getTime(), NOW), "02/05/2025 às 07:05");
  // Inválidos viram vazio (a linha do histórico não mostra hora quebrada)
  assert.equal(formatPlayedAt(0, NOW), "");
  assert.equal(formatPlayedAt(undefined, NOW), "");
});
