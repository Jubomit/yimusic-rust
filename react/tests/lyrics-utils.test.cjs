// Testes das funções puras de letras. Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");
const { cleanTitle, primaryArtist, pickLyricsResult, parseLrc, serializeLrc } = require("../electron/lyrics-utils.cjs");

test("cleanTitle remove ruído de vídeo/remaster/feat", () => {
  assert.equal(cleanTitle("Blinding Lights (Official Video)"), "Blinding Lights");
  assert.equal(cleanTitle("Song [Official Audio] (Lyric Video)"), "Song");
  assert.equal(cleanTitle("Yesterday - Remastered 2009"), "Yesterday");
  assert.equal(cleanTitle("Hello (feat. Someone)"), "Hello");
  assert.equal(cleanTitle("Hello feat. Someone"), "Hello");
  assert.equal(cleanTitle("Song - Radio Edit"), "Song");
});

test("cleanTitle preserva parênteses legítimos e nunca devolve vazio", () => {
  assert.equal(cleanTitle("(I Can't Get No) Satisfaction"), "(I Can't Get No) Satisfaction");
  assert.equal(cleanTitle("Run (Part 2)"), "Run (Part 2)");
  assert.equal(cleanTitle("(Official Video)"), "(Official Video)");
  assert.equal(cleanTitle(null), "");
});

test("primaryArtist pega o primeiro artista", () => {
  assert.equal(primaryArtist("Artist A, Artist B"), "Artist A");
  assert.equal(primaryArtist("Artist A & Artist B"), "Artist A");
  assert.equal(primaryArtist("Artist A feat. Artist B"), "Artist A");
  assert.equal(primaryArtist("Artist A x Artist B"), "Artist A");
  assert.equal(primaryArtist("Alt-J"), "Alt-J");
  assert.equal(primaryArtist(""), "");
});

test("pickLyricsResult escolhe a duração mais próxima, prefere sincronizada, respeita 5 s", () => {
  const a = { id: 1, duration: 200, syncedLyrics: "[00:01.00]a" };
  const b = { id: 2, duration: 181, syncedLyrics: "[00:01.00]b" };
  const c = { id: 3, duration: 180, plainLyrics: "texto" };
  assert.equal(pickLyricsResult([a, b, c], 180).id, 2);
  assert.equal(pickLyricsResult([a, c], 180).id, 3);
  assert.equal(pickLyricsResult([a], 180), null);
  assert.equal(pickLyricsResult([a], 0).id, 1);
  assert.equal(pickLyricsResult(null, 180), null);
});

test("parseLrc: vários carimbos, ordenação e linha vazia", () => {
  const out = parseLrc("[00:10.00][00:50.50]refrão\n[00:05.00]\n[ar:x]\n[00:20]fim");
  assert.deepEqual(out, [
    { time: 5, text: "♪" },
    { time: 10, text: "refrão" },
    { time: 20, text: "fim" },
    { time: 50.5, text: "refrão" }
  ]);
});

test("parseLrc aplica [offset:] (positivo = mais cedo) sem passar de 0", () => {
  const out = parseLrc("[offset:+1000]\n[00:00.50]a\n[00:10.00]b");
  assert.deepEqual(out, [
    { time: 0, text: "a" },
    { time: 9, text: "b" }
  ]);
});

test("parseLrc: linhas em branco em massa não travam (era O(n²) com \\s* e flag m)", () => {
  const t0 = Date.now();
  parseLrc("\n".repeat(200_000) + "[00:01.00]x");
  assert.ok(Date.now() - t0 < 500, "parseLrc demorou demais");
});

test("parseLrc: teto de linhas e offset ainda funciona", () => {
  const big = Array.from({ length: 9000 }, (_, i) => `[00:${String(i % 60).padStart(2, "0")}.00]a`).join("\n");
  assert.ok(parseLrc(big).length <= 5000);
  assert.equal(parseLrc("[offset:+500]\n[00:10.00]x")[0].time, 9.5);
});

// #16 (Fase 4): serialização para .lrc na exportação da letra
test("serializeLrc: carimbos [mm:ss.xx], ordenação e tags ti/ar", () => {
  const out = serializeLrc(
    [{ time: 61.5, text: "refrão" }, { time: 5, text: "intro" }],
    { title: "Faixa", artist: "Artista" }
  );
  assert.equal(out, "[ti:Faixa]\r\n[ar:Artista]\r\n[00:05.00]intro\r\n[01:01.50]refrão\r\n");
});

test("serializeLrc aplica o ajuste manual nos carimbos (t − offset, sem passar de 0)", () => {
  const lines = [{ time: 10, text: "a" }, { time: 0.4, text: "b" }, { time: 120, text: "c" }];
  // As linhas saem em ordem de tempo (como o parseLrc lê), com o ajuste aplicado
  assert.equal(serializeLrc(lines, { offset: 1 }), "[00:00.00]b\r\n[00:09.00]a\r\n[01:59.00]c\r\n");
  assert.equal(serializeLrc(lines, { offset: -0.5 }), "[00:00.90]b\r\n[00:10.50]a\r\n[02:00.50]c\r\n");
  // offset inválido vale 0
  assert.equal(serializeLrc([{ time: 10, text: "a" }], { offset: "x" }), "[00:10.00]a\r\n");
});

test("serializeLrc: texto com quebra/colchete vira uma linha LRC válida; arredonda centésimos", () => {
  assert.equal(serializeLrc([{ time: 9.999, text: "a\nb]c" }]), "[00:10.00]a b c\r\n");
  // sem linhas não há conteúdo (o chamador recusa antes)
  assert.equal(serializeLrc(null), "");
});
