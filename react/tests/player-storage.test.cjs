// Testes do storage do player: histórico com posição ("Continuar de onde parou") e as
// preferências novas (rate, compressor, historyEnabled). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

// localStorage não existe no Node: mock mínimo antes de usar as funções de storage
const store = new Map();
globalThis.localStorage = {
  getItem: (k) => (store.has(k) ? store.get(k) : null),
  setItem: (k, v) => store.set(k, String(v)),
  removeItem: (k) => store.delete(k)
};

const TRACK = {
  id: "abcdefghijk",
  title: "Faixa de teste",
  artist: "Artista",
  album: "Álbum",
  duration: 200,
  cover: "",
  color: "#ff0033",
  secondaryColor: "#7928ca"
};

test("saveHistory/loadHistory: item do histórico guarda position (segundos) junto de playedAt", async () => {
  const { saveHistory, loadHistory } = await load("src/context/player/storage.js");
  saveHistory([{ ...TRACK, playedAt: 1700000000000, position: 95 }]);
  const [item] = loadHistory();
  assert.equal(item.id, TRACK.id);
  assert.equal(item.title, TRACK.title);
  assert.equal(item.playedAt, 1700000000000);
  assert.equal(item.position, 95);
});

test("saveHistory/loadHistory: sem position o item não ganha o campo; position inválida é descartada", async () => {
  const { saveHistory, loadHistory } = await load("src/context/player/storage.js");
  store.clear();
  saveHistory([{ ...TRACK, playedAt: 123 }]);
  let items = loadHistory();
  assert.equal(items.length, 1);
  assert.equal("position" in items[0], false);
  // Valor adulterado no localStorage (texto/objeto) não derruba a leitura
  store.set("ytm_play_history", JSON.stringify([{ ...TRACK, position: "x" }, { ...TRACK, id: "bbbbbbbbbbb", position: 42.7 }]));
  items = loadHistory();
  assert.equal("position" in items[0], false);
  // Position válida é arredondada para segundos inteiros
  assert.equal(items[1].position, 42);
});

test("resumePositionFrom: só vale depois de 30 s e antes de 95% da duração", async () => {
  const { resumePositionFrom } = await load("src/context/player/storage.js");
  assert.equal(resumePositionFrom({ ...TRACK, position: 31 }), 31);
  assert.equal(resumePositionFrom({ ...TRACK, position: 30 }), 0); // 30 s exatos não valem
  assert.equal(resumePositionFrom({ ...TRACK, position: 190 }), 0); // 95% de 200 = 190: já acabou
  assert.equal(resumePositionFrom({ ...TRACK, position: 189 }), 189);
  assert.equal(resumePositionFrom({ ...TRACK, duration: 0, position: 120 }), 120); // sem duração, vale a posição
  assert.equal(resumePositionFrom(null), 0);
  assert.equal(resumePositionFrom({ ...TRACK }), 0);
});

test("loadPrefs: historyEnabled vem true por padrão e persiste quando salvo", async () => {
  const { loadPrefs, writeJson, PREFS_KEY } = await load("src/context/player/storage.js");
  store.clear();
  let prefs = loadPrefs();
  assert.equal(prefs.historyEnabled, true);
  assert.equal(prefs.rate, 1);
  assert.equal(prefs.compressor, false);
  // Prefs salvas (inclusive desligando o histórico) voltam na leitura
  writeJson(PREFS_KEY, { ...prefs, historyEnabled: false, rate: 1.5, compressor: true });
  prefs = loadPrefs();
  assert.equal(prefs.historyEnabled, false);
  assert.equal(prefs.rate, 1.5);
  assert.equal(prefs.compressor, true);
});

test("loadPrefs: rate fora de 0.5–2 e tipos errados caem no padrão", async () => {
  const { loadPrefs, writeJson, PREFS_KEY } = await load("src/context/player/storage.js");
  writeJson(PREFS_KEY, { rate: 4, compressor: "sim", historyEnabled: 1, volume: 0.5 });
  const prefs = loadPrefs();
  assert.equal(prefs.rate, 1);
  assert.equal(prefs.compressor, false);
  assert.equal(prefs.historyEnabled, true);
  assert.equal(prefs.volume, 0.5); // campo já existente continua sendo lido
});

// #14 (Fase 4): tamanho da fonte das letras (12–48 px, inteiro)
test("loadPrefs: lyricsFontSize valida 12–48, arredonda e cai no padrão 32 com tipo errado", async () => {
  const { loadPrefs, writeJson, PREFS_KEY } = await load("src/context/player/storage.js");
  store.clear();
  assert.equal(loadPrefs().lyricsFontSize, 32);
  writeJson(PREFS_KEY, { lyricsFontSize: 40 });
  assert.equal(loadPrefs().lyricsFontSize, 40);
  writeJson(PREFS_KEY, { lyricsFontSize: 99 });
  assert.equal(loadPrefs().lyricsFontSize, 48);
  writeJson(PREFS_KEY, { lyricsFontSize: 3 });
  assert.equal(loadPrefs().lyricsFontSize, 12);
  writeJson(PREFS_KEY, { lyricsFontSize: 20.6 });
  assert.equal(loadPrefs().lyricsFontSize, 21);
  writeJson(PREFS_KEY, { lyricsFontSize: "x" });
  assert.equal(loadPrefs().lyricsFontSize, 32);
});
