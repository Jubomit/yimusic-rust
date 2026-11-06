// Testes das funções puras do frontend (ESM carregado por import dinâmico). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

test("formatTime: m:ss, h:mm:ss e entradas inválidas", async () => {
  const { formatTime, formatDuration } = await load("src/utils/time.js");
  assert.equal(formatTime(0), "0:00");
  assert.equal(formatTime(65), "1:05");
  assert.equal(formatTime(3599), "59:59");
  assert.equal(formatTime(3600), "1:00:00");
  assert.equal(formatTime(3723), "1:02:03");
  for (const bad of [NaN, Infinity, -1, undefined, null]) assert.equal(formatTime(bad), "0:00");
  assert.equal(formatDuration(0), "");
});

test("filterTracks: palavras em qualquer ordem, sem acento nem caixa", async () => {
  const { filterTracks } = await load("src/utils/trackFilter.js");
  const t = [
    { title: "Hello", artist: "Adele", album: "25" },
    { title: "Açaí", artist: "Banda", album: "" },
    { title: "Sem campos" }
  ];
  assert.equal(filterTracks(t, "adele hello").length, 1);
  assert.equal(filterTracks(t, "HELLO   adele").length, 1);
  assert.equal(filterTracks(t, "acai").length, 1);
  assert.equal(filterTracks(t, "adele zzz").length, 0);
  assert.equal(filterTracks(t, "   ").length, 3);
  assert.equal(filterTracks(t, "").length, 3);
});

test("isAccountValid: nome vazio ou curto vale; sem texto, sem conexão ou e-mail ruim não", async () => {
  const { isAccountValid } = await load("src/utils/account.js");
  const ok = { isConnected: true, name: "A", email: "" };
  assert.equal(isAccountValid(ok), true);
  assert.equal(isAccountValid({ ...ok, name: "" }), true);
  assert.equal(isAccountValid({ ...ok, name: 5 }), false);
  assert.equal(isAccountValid({ ...ok, isConnected: false }), false);
  assert.equal(isAccountValid({ ...ok, email: "sem-arroba" }), false);
  assert.equal(isAccountValid(null), false);
});

test("seekKeys: setas movem a barra", async () => {
  const { seekKeys } = await load("src/utils/a11y.js");
  const calls = [];
  const props = seekKeys({ current: 30, duration: 100, onSeek: (t) => calls.push(t) });
  const press = (init) => {
    const e = { key: "ArrowRight", shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, ...init, preventDefault() {}, stopPropagation() {} };
    props.onKeyDown(e);
  };
  press({});
  press({ key: "ArrowLeft", shiftKey: true });
  assert.deepEqual(calls, [35, 15]);
  assert.equal(props["aria-valuetext"], "0:30 de 1:40");
});

test("cleanArtists: aceita só {name, id de canal}, corta e descarta o resto", async () => {
  const { cleanArtists, MAX_TRACK_ARTISTS } = await load("src/utils/trackArtists.js");
  const ch = "UC" + "a".repeat(22);
  assert.deepEqual(cleanArtists([{ name: "A", id: ch }, { name: "B", id: "" }]), [{ name: "A", id: ch }, { name: "B", id: "" }]);
  // id fora do formato vira texto simples (sem link)
  assert.deepEqual(cleanArtists([{ name: "A", id: "../x" }, { name: "B", id: "UC123" }]), [{ name: "A", id: "" }, { name: "B", id: "" }]);
  assert.deepEqual(cleanArtists([{ name: "" }, { name: 5 }, null, "x", { name: "x".repeat(201) }]), []);
  for (const bad of [undefined, null, {}, "x", 3]) assert.deepEqual(cleanArtists(bad), []);
  assert.equal(cleanArtists(Array.from({ length: 50 }, (_, i) => ({ name: `a${i}` }))).length, MAX_TRACK_ARTISTS);
});
