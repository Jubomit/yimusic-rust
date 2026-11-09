// Testes do import/export de playlists (#38). Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");

const load = (p) => import(require("node:url").pathToFileURL(require("node:path").join(__dirname, "..", p)).href);

test("toM3U + parseM3U: round-trip preserva ids e título", async () => {
  const { toM3U, parseM3U } = await load("src/utils/playlistIO.js");
  const tracks = [
    { id: "dQw4w9WgXcQ", title: "Never Gonna Give You Up", artist: "Rick Astley", duration: 213 },
    { id: "fJ9rUzIMcZQ", title: "Bohemian Rhapsody", artist: "Queen", duration: 355 }
  ];
  const text = toM3U(tracks, "Minha Lista");
  assert.match(text, /^#EXTM3U\n/);
  assert.match(text, /#PLAYLIST:Minha Lista\n/);
  const parsed = parseM3U(text);
  assert.equal(parsed.title, "Minha Lista");
  assert.deepEqual(parsed.ids, tracks.map((t) => t.id));
});

test("toM3U: sem duração vira -1; rótulo artista - título", async () => {
  const { toM3U } = await load("src/utils/playlistIO.js");
  const text = toM3U([{ id: "dQw4w9WgXcQ", title: "X", artist: "Y" }], "");
  assert.match(text, /#EXTINF:-1,Y - X\n/);
  assert.ok(!text.includes("#PLAYLIST:"));
});

test("parseM3U: tolera youtu.be, shorts, id solto, CRLF e lixo; descarta repetidos", async () => {
  const { parseM3U } = await load("src/utils/playlistIO.js");
  const text = [
    "#EXTM3U",
    "#EXTINF:213,Rick Astley - Never",
    "https://youtu.be/dQw4w9WgXcQ",
    "",
    "https://www.youtube.com/shorts/fJ9rUzIMcZQ",
    "fJ9rUzIMcZQ", // repetido: descarta
    "linha qualquer sem id",
    "curto" // não tem 11 chars de [\w-]
  ].join("\r\n");
  const parsed = parseM3U(text);
  assert.deepEqual(parsed.ids, ["dQw4w9WgXcQ", "fJ9rUzIMcZQ"]);
  assert.equal(parsed.title, "");
});

test("parseM3U: texto vazio/nulo nunca lança", async () => {
  const { parseM3U } = await load("src/utils/playlistIO.js");
  assert.deepEqual(parseM3U(""), { title: "", ids: [] });
  assert.deepEqual(parseM3U(null), { title: "", ids: [] });
});

test("toJSON + parseJSON: round-trip; array solto e JSON inválido", async () => {
  const { toJSON, parseJSON } = await load("src/utils/playlistIO.js");
  const tracks = [
    { id: "dQw4w9WgXcQ", title: "Never", artist: "Rick", duration: 213 },
    { id: "semid", title: "Lixo", artist: "", duration: NaN }
  ];
  const json = toJSON(tracks, "Lista");
  assert.equal(json.version, 1);
  assert.equal(json.tracks[0].id, "dQw4w9WgXcQ");
  assert.equal(json.tracks[1].duration, null);
  const parsed = parseJSON(JSON.stringify(json));
  assert.equal(parsed.title, "Lista");
  assert.deepEqual(parsed.ids, ["dQw4w9WgXcQ"]);
  // Array solto de faixas também vale
  const arr = parseJSON(JSON.stringify([{ id: "fJ9rUzIMcZQ" }]));
  assert.deepEqual(arr.ids, ["fJ9rUzIMcZQ"]);
  // JSON inválido lança (o chamador trata)
  assert.throws(() => parseJSON("não é json"));
});

test("safeFileName: remove caracteres proibidos e limita tamanho", async () => {
  const { safeFileName } = await load("src/utils/playlistIO.js");
  assert.equal(safeFileName('Minha/Lista: "Top" 10?', "m3u8"), "MinhaLista Top 10.m3u8");
  assert.equal(safeFileName("", "json"), "playlist.json");
  assert.ok(safeFileName("x".repeat(300), "json").length <= 85);
});
