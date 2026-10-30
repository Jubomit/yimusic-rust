const test = require("node:test");
const assert = require("node:assert/strict");
const { normalizeQuery, queryTokens, rankSearchTracks, shelfItems, correctedQuery, videoIdFromQuery } = require("../electron/search-utils.cjs");

const t = (id, title, artist = "X") => ({ id, title, artist });
const ids = (list) => list.map((x) => x.id);

test("normalizeQuery: sem acento, caixa e espaços repetidos", () => {
  assert.equal(normalizeQuery("  Minha  ÚLTIMA   Carta "), "minha ultima carta");
  assert.equal(normalizeQuery(null), "");
  assert.equal(normalizeQuery(42), "42");
});

test("queryTokens: pontuação vira separador, letras de outros alfabetos ficam", () => {
  assert.deepEqual(queryTokens("Arima Kousei (Shigatsu) | Minha Ultima Carta"), [
    "arima", "kousei", "shigatsu", "minha", "ultima", "carta"
  ]);
  assert.deepEqual(queryTokens("Eazy-E"), ["eazy", "e"]);
  assert.deepEqual(queryTokens("四月は君の嘘"), ["四月は君の嘘"]);
  assert.deepEqual(queryTokens("| - ( ) !!"), []);
  assert.deepEqual(queryTokens(""), []);
});

test("rankSearchTracks: vídeo com sufixo no título sobe acima de músicas que não batem (relato Arima)", () => {
  const q = "Arima Kousei (Shigatsu Wa Kimi no Uso) | Minha Ultima Carta";
  const songs = [t("s1", "ラストシーン - Last Scene"), t("s2", "Rap do Arima Kousei: Mentira em Abril", "Enygma")];
  const videos = [
    t("v1", "Arima Kousei (Shigatsu Wa Kimi no Uso) | Minha Ultima Carta |  D.Y.A", "Dya Rapper"),
    t("v2", "Your Lie in April OP")
  ];
  assert.deepEqual(ids(rankSearchTracks(q, songs, videos)), ["v1", "s1", "s2", "v2"]);
});

test("rankSearchTracks: palavras podem estar no artista", () => {
  const songs = [t("s1", "Outra")];
  const videos = [t("v1", "Blinding Lights", "The Weeknd")];
  assert.deepEqual(ids(rankSearchTracks("the weeknd blinding lights", songs, videos)), ["v1", "s1"]);
});

test("rankSearchTracks: busca curta mantém músicas primeiro (sem promoção por palavras)", () => {
  const songs = [t("s1", "Blinding Lights", "The Weeknd")];
  const videos = [t("v1", "Blinding Lights (Lyrics)")];
  assert.deepEqual(ids(rankSearchTracks("Blinding Lights", songs, videos)), ["s1", "v1"]);
});

test("rankSearchTracks: título idêntico de vídeo vence mesmo em busca curta", () => {
  const songs = [t("s1", "Hello")];
  const videos = [t("v1", "Hello Eazy-E Remix (Full version)"), t("v2", "hello")];
  assert.deepEqual(ids(rankSearchTracks("Hello", songs, videos)), ["v2", "s1", "v1"]);
});

test("rankSearchTracks: música que cobre tudo vem antes do vídeo que cobre tudo", () => {
  const songs = [t("s0", "Nada"), t("s1", "Minha Ultima Carta", "D.Y.A")];
  const videos = [t("v1", "Minha Ultima Carta | D.Y.A (Clipe)")];
  assert.deepEqual(ids(rankSearchTracks("minha ultima carta", songs, videos)), ["s1", "v1", "s0"]);
});

test("rankSearchTracks: palavra parcial não conta (precisa da palavra inteira)", () => {
  const songs = [t("s1", "A")];
  const videos = [t("v1", "Cartas de minha ultima vida")];
  assert.deepEqual(ids(rankSearchTracks("minha ultima carta", songs, videos)), ["s1", "v1"]);
});

test("rankSearchTracks: sem id repetido, ignora nulos, listas vazias", () => {
  const songs = [t("a", "x y z"), null, t("b", "q")];
  const videos = [t("a", "x y z"), null];
  assert.deepEqual(ids(rankSearchTracks("x y z", songs, videos)), ["a", "b"]);
  assert.deepEqual(rankSearchTracks("x y z", [], []), []);
  assert.deepEqual(ids(rankSearchTracks("", [t("a", "")], [])), ["a"]);
});

test("rankSearchTracks: busca só com pontuação não promove nada", () => {
  const songs = [t("s1", "A")];
  const videos = [t("v1", "B")];
  assert.deepEqual(ids(rankSearchTracks("| | |", songs, videos)), ["s1", "v1"]);
});

test("shelfItems: usa o atalho do tipo quando existe", () => {
  assert.deepEqual(shelfItems({ songs: { contents: [1, 2] }, contents: [] }, "songs"), [1, 2]);
});

test("shelfItems: \"Você quis dizer\" antes da MusicShelf não zera os resultados", () => {
  const res = {
    contents: [
      { type: "ItemSection", contents: [{ type: "DidYouMean" }] },
      { type: "MusicShelf", contents: [{ id: "B3FFClTdi1E" }] }
    ]
  };
  assert.deepEqual(shelfItems(res, "videos"), [{ id: "B3FFClTdi1E" }]);
});

test("shelfItems: resposta vazia, nula ou sem MusicShelf vira lista vazia", () => {
  assert.deepEqual(shelfItems(null, "songs"), []);
  assert.deepEqual(shelfItems({}, "songs"), []);
  assert.deepEqual(shelfItems({ contents: [{ type: "ItemSection", contents: [{}] }] }, "songs"), []);
  assert.deepEqual(shelfItems({ songs: { contents: null }, contents: [] }, "songs"), []);
});

test("rankSearchTracks: sem correspondência de texto, o melhor resultado do YouTube vem primeiro e usa a cópia da lista", () => {
  const songs = [t("s1", "Carta de Amor")];
  const videos = [t("v0", "Outra"), { ...t("v1", "Arima Kousei | Minha Ultima Carta | D.Y.A"), album: "da lista" }];
  const top = t("v1", "Arima Kousei | Minha Ultima Carta | D.Y.A");
  const out = rankSearchTracks("arima kousey minha utima carta", songs, videos, { top });
  assert.deepEqual(ids(out), ["v1", "s1", "v0"]);
  assert.equal(out[0].album, "da lista");
});

test("rankSearchTracks: melhor resultado fora das listas entra mesmo assim; nulo é ignorado", () => {
  assert.deepEqual(ids(rankSearchTracks("x", [t("s1", "A")], [], { top: t("z", "Z") })), ["z", "s1"]);
  assert.deepEqual(ids(rankSearchTracks("x", [t("s1", "A")], [], { top: null })), ["s1"]);
});

test("rankSearchTracks: busca corrigida vale para título idêntico e para as palavras", () => {
  const songs = [t("s1", "A")];
  const videos = [t("v1", "Blinding Lights"), t("v2", "x")];
  assert.deepEqual(ids(rankSearchTracks("blindin lites", songs, videos, { corrected: "blinding lights" })), ["v1", "s1", "v2"]);
  const v3 = [t("v3", "Minha Última Carta | D.Y.A")];
  assert.deepEqual(ids(rankSearchTracks("minha utima carta", songs, v3, { corrected: "minha última carta" })), ["v3", "s1"]);
});

test("correctedQuery: lê \"Mostrando resultados para\", ignora \"Você quis dizer\"", () => {
  const srf = { contents: [{ type: "ItemSection", contents: [{ type: "ShowingResultsFor", corrected_query: { text: " arima kousei " } }] }] };
  assert.equal(correctedQuery(srf), "arima kousei");
  const dym = { contents: [{ type: "ItemSection", contents: [{ type: "DidYouMean", corrected_query: { text: "x" } }] }] };
  assert.equal(correctedQuery(dym), "");
  assert.equal(correctedQuery(null), "");
  assert.equal(correctedQuery({ contents: [null, { contents: [null] }] }), "");
  const long = { contents: [{ contents: [{ type: "ShowingResultsFor", corrected_query: { text: "a".repeat(500) } }] }] };
  assert.equal(correctedQuery(long).length, 200);
});

test("videoIdFromQuery: links do YouTube e YouTube Music", () => {
  const id = "B3FFClTdi1E";
  for (const q of [
    `https://www.youtube.com/watch?v=${id}&t=10`,
    `youtube.com/watch?v=${id}`,
    `https://m.youtube.com/watch?v=${id}`,
    `https://music.youtube.com/watch?v=${id}&list=RDAMVM${id}`,
    `https://youtu.be/${id}?si=abc`,
    `youtu.be/${id}`,
    `https://youtube.com/shorts/${id}`,
    `https://www.youtube.com/embed/${id}`,
    `  ${id}  `
  ]) assert.equal(videoIdFromQuery(q), id, q);
});

test("videoIdFromQuery: recusa o que não é link de vídeo do YouTube", () => {
  for (const q of [
    "imagination", // 11 letras, é palavra
    "Blinding Lights",
    "https://evil.com/watch?v=B3FFClTdi1E",
    "https://youtube.com.evil.com/watch?v=B3FFClTdi1E",
    "https://evil.com/?u=youtube.com/watch?v=B3FFClTdi1E",
    "https://www.youtube.com/watch?v=curto",
    "https://www.youtube.com/watch?v=B3FFClTdi1E1",
    "https://www.youtube.com/playlist?list=PLabc",
    "https://www.youtube.com/@canal",
    "javascript:alert(1)",
    "",
    null
  ]) assert.equal(videoIdFromQuery(q), "", String(q));
});

test("rankSearchTracks: título idêntico e todas as palavras vencem o melhor resultado personalizado", () => {
  // Logado, o YouTube sugeriu um cover do Bongo Cat para "Blinding Lights"
  const songs = [t("bongo", "Blinding Lights", "Bongo Cat")];
  const videos = [t("weeknd", "Blinding Lights", "The Weeknd")];
  assert.deepEqual(ids(rankSearchTracks("Blinding Lights", songs, videos, { top: songs[0] })), ["weeknd", "bongo"]);
  // e "Arima e Kaori" para a busca do D.Y.A com erro de digitação
  const s2 = [t("apolo", "Arima e Kaori(A morte se apaixonou pela vida)", "Apolo Rapper")];
  const v2 = [t("dya", "Arima Kousei (Shigatsu Wa Kimi no Uso) | Minha Ultima Carta |  D.Y.A", "Dya Rapper")];
  const out = rankSearchTracks("arima kousey minha utima carta", s2, v2, { top: s2[0], corrected: "arima kousei minha última carta" });
  assert.deepEqual(ids(out), ["dya", "apolo"]);
});
