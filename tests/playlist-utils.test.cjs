const test = require("node:test");
const assert = require("node:assert/strict");
const { stripVl, dedupeCards } = require("../electron/playlist-utils.cjs");

test("stripVl: tira só o prefixo VL", () => {
  assert.equal(stripVl("VLPLabc"), "PLabc");
  assert.equal(stripVl("PLabc"), "PLabc");
  assert.equal(stripVl("PLVLabc"), "PLVLabc");
});

test("dedupeCards: mesma playlist com e sem VL vira uma só (a primeira)", () => {
  const out = dedupeCards([
    { id: "PLx", browseId: "VLPLx", title: "A" },
    { id: "PLy", browseId: "VLPLy", title: "B" },
    { id: "VLPLx", browseId: "VLPLx", title: "A de novo" }
  ]);
  assert.deepEqual(out.map((c) => c.title), ["A", "B"]);
});

test("dedupeCards: títulos iguais com ids diferentes continuam (são playlists distintas)", () => {
  const out = dedupeCards([
    { id: "PL1", title: "musica" },
    { id: "PL2", title: "musica" }
  ]);
  assert.equal(out.length, 2);
});

test("dedupeCards: ignora nulos, itens sem id e entrada ausente", () => {
  assert.deepEqual(dedupeCards([null, {}, { id: "" }, { id: "PLz" }]).map((c) => c.id), ["PLz"]);
  assert.deepEqual(dedupeCards(undefined), []);
});

const {
  findRemoveAction,
  groupPlaylistItems,
  versionIdsFromUpNext,
  findDuplicate,
  interpretEditResponse
} = require("../electron/playlist-utils.cjs");
const { isSetVideoId } = require("../electron/security-utils.cjs");

const A = "BSTsnWoslP4"; // versão "música"
const V = "fJ9rUzIMcZQ"; // videoclipe da mesma música
const B = "dQw4w9WgXcQ";
const track = (id, title = id) => ({ id, title, artist: "X" });

test("findRemoveAction: acha setVideoId/removedVideoId no payload do menu (formato medido em 2026-10-21)", () => {
  const payloads = [
    { videoId: A }, // "Tocar a seguir"
    { playlistId: "PLx", actions: [{ action: "ACTION_REMOVE_VIDEO", setVideoId: "56B44F6D10557CC6", removedVideoId: A }] }
  ];
  assert.deepEqual(findRemoveAction(payloads), { setVideoId: "56B44F6D10557CC6", removedVideoId: A });
});

test("findRemoveAction: playlist de terceiros (sem ação de remover) e entradas estranhas devolvem null", () => {
  assert.equal(findRemoveAction([{ videoId: A }, null, "x"]), null);
  assert.equal(findRemoveAction(undefined), null);
  // setVideoId malformado não vale
  assert.equal(findRemoveAction([{ action: "ACTION_REMOVE_VIDEO", setVideoId: "a b<script>" }]), null);
  // profundidade limitada: aninhamento absurdo não estoura a pilha
  let deep = { action: "ACTION_REMOVE_VIDEO", setVideoId: "S1" };
  for (let i = 0; i < 50; i++) deep = { x: deep };
  assert.equal(findRemoveAction(deep), null);
});

test("groupPlaylistItems: cópias da mesma faixa viram uma linha com todos os setVideoIds, na ordem", () => {
  const { tracks, duplicates } = groupPlaylistItems([
    { track: track(A), setVideoId: "S1" },
    { track: track(B), setVideoId: "S2" },
    { track: track(A), setVideoId: "S3" },
    { track: track(A), setVideoId: "S4" }
  ]);
  assert.deepEqual(tracks.map((t) => [t.id, t.copies, t.setVideoIds]), [
    [A, 3, ["S1", "S3", "S4"]],
    [B, 1, ["S2"]]
  ]);
  assert.equal(duplicates, 2);
});

test("groupPlaylistItems: sem setVideoId (playlist de terceiros) conta 1 cópia; ignora nulos", () => {
  const { tracks, duplicates } = groupPlaylistItems([null, { track: null }, { track: track(A) }, { track: track(A) }]);
  assert.deepEqual(tracks.map((t) => [t.id, t.copies]), [[A, 1]]);
  assert.equal(duplicates, 0);
  assert.deepEqual(groupPlaylistItems(undefined), { tracks: [], duplicates: 0 });
});

test("versionIdsFromUpNext: primary + counterpart (versão música × videoclipe), sem o próprio id", () => {
  const wrapper = { primary: { video_id: A }, counterpart: [{ video_id: V }] };
  assert.deepEqual(versionIdsFromUpNext(wrapper, A), [V]);
  assert.deepEqual(versionIdsFromUpNext(wrapper, V), [A]);
});

test("versionIdsFromUpNext: grupo que não contém o videoId (outra faixa) ou vazio não vale", () => {
  assert.deepEqual(versionIdsFromUpNext({ primary: { video_id: A }, counterpart: [{ video_id: V }] }, B), []);
  assert.deepEqual(versionIdsFromUpNext(null, A), []);
  assert.deepEqual(versionIdsFromUpNext({ video_id: A }, A), []);
  assert.deepEqual(versionIdsFromUpNext({ primary: { video_id: A }, counterpart: [{ video_id: "curto" }, null] }, A), []);
});

test("findDuplicate: exato tem prioridade; versão pelo id da contraparte; nada = null", () => {
  const list = [track(A, "Bohemian Rhapsody"), track(B)];
  assert.equal(findDuplicate(list, A).kind, "exact");
  const v = findDuplicate(list, V, [A]);
  assert.equal(v.kind, "version");
  assert.equal(v.track.title, "Bohemian Rhapsody");
  assert.equal(findDuplicate(list, V), null);
  assert.equal(findDuplicate(list, "zzzzzzzzzzz", [V]), null);
  assert.equal(findDuplicate(undefined, A), null);
});

test("findDuplicate: título igual com id diferente e sem contraparte NÃO é duplicata (sem falso positivo)", () => {
  assert.equal(findDuplicate([track(A, "Intro")], B), null);
});

test("interpretEditResponse: respostas reais de /browse/edit_playlist", () => {
  // sucesso traz confirmDialogRenderer em frameworkUpdates: não pode virar falha nem duplicata
  assert.equal(
    interpretEditResponse({ success: true, data: { status: "STATUS_SUCCEEDED", frameworkUpdates: { renderers: ["confirmDialogRenderer"] } } }),
    "ok"
  );
  // duplicata com DEDUPE_OPTION_CHECK: STATUS_FAILED só com runAttestationCommand
  assert.equal(interpretEditResponse({ success: true, data: { status: "STATUS_FAILED", actions: [{ runAttestationCommand: {} }] } }), "failed");
  assert.equal(interpretEditResponse({ success: true, data: {} }), "unknown");
  assert.equal(interpretEditResponse({ success: false, data: { status: "STATUS_SUCCEEDED" } }), "failed");
  assert.equal(interpretEditResponse(null), "failed");
});

test("isSetVideoId: aceita o formato do YouTube, recusa vazio, espaço, longo e não-string", () => {
  assert.equal(isSetVideoId("56B44F6D10557CC6"), true);
  for (const bad of ["", "a b", "x".repeat(65), 123, null, undefined, "../x"]) assert.equal(isSetVideoId(bad), false, String(bad));
});

const { parseAddedTimes, findContinuationToken, copiesToRemove } = require("../electron/playlist-utils.cjs");

test("parseAddedTimes: lê setVideoId → voteSortValue da resposta crua (formato medido em 2026-10-21)", () => {
  const raw = JSON.stringify({
    a: { playlistItemData: { playlistSetVideoId: "56B44F6D10557CC6", videoId: A, voteSortValue: 1792569048 } },
    b: [{ playlistItemData: { playlistSetVideoId: "289F4A46DF0A30D2", videoId: A, voteSortValue: "1792569051" } }],
    sem: { playlistItemData: { videoId: B } },
    lixo: { playlistItemData: { playlistSetVideoId: "a b", voteSortValue: 1 } }
  });
  assert.deepEqual([...parseAddedTimes(raw)], [
    ["56B44F6D10557CC6", 1792569048],
    ["289F4A46DF0A30D2", 1792569051]
  ]);
  assert.equal(parseAddedTimes(undefined).size, 0);
});

test("findContinuationToken: continuationCommand ou nextContinuationData; sem token = null", () => {
  assert.equal(findContinuationToken(JSON.stringify({ c: { continuationCommand: { token: "4qmFsgK", request: "X" } } })), "4qmFsgK");
  assert.equal(findContinuationToken(JSON.stringify({ c: [{ nextContinuationData: { continuation: "abc%3D" } }] })), "abc%3D");
  assert.equal(findContinuationToken("{}"), null);
});

test("copiesToRemove: fica a cópia mais antiga, mesmo se a nova aparece antes na lista", () => {
  const times = new Map([
    ["NOVA", 1792569999],
    ["ORIG", 1792560000],
    ["MEIO", 1792565000]
  ]);
  // playlist que põe a faixa nova no topo: ordem exibida NOVA, ORIG
  assert.deepEqual(copiesToRemove(["NOVA", "ORIG"], times), ["NOVA"]);
  assert.deepEqual(copiesToRemove(["ORIG", "MEIO", "NOVA"], times), ["MEIO", "NOVA"]);
});

test("copiesToRemove: sem horário de todas fica a primeira; 1 cópia não remove nada", () => {
  assert.deepEqual(copiesToRemove(["S1", "S2", "S3"], new Map([["S2", 1]])), ["S2", "S3"]);
  assert.deepEqual(copiesToRemove(["S1", "S2"], null), ["S2"]);
  assert.deepEqual(copiesToRemove(["S1"], new Map()), []);
  assert.deepEqual(copiesToRemove(undefined, null), []);
});

const { setVideoIdFromAddResponse, buildReplaceActions } = require("../electron/playlist-utils.cjs");

test("setVideoIdFromAddResponse: lê o setVideoId da cópia criada, só da faixa pedida", () => {
  const data = {
    status: "STATUS_SUCCEEDED",
    playlistEditResults: [
      { playlistEditVideoAddedResultData: { videoId: B, setVideoId: "AAA111" } },
      { playlistEditVideoAddedResultData: { videoId: A, setVideoId: "BBB222" } }
    ]
  };
  assert.equal(setVideoIdFromAddResponse(data, A), "BBB222");
  assert.equal(setVideoIdFromAddResponse(data, V), null);
});

test("setVideoIdFromAddResponse: resposta sem resultado ou com id malformado → null", () => {
  assert.equal(setVideoIdFromAddResponse(undefined, A), null);
  assert.equal(setVideoIdFromAddResponse({ playlistEditResults: "x" }, A), null);
  assert.equal(setVideoIdFromAddResponse({ playlistEditResults: [{ playlistEditVideoAddedResultData: { videoId: A, setVideoId: "a b" } }] }, A), null);
});

test("buildReplaceActions: move a nova para antes da antiga e só depois remove a antiga", () => {
  const actions = buildReplaceActions({ newSetVideoId: "NEW", oldSetVideoId: "OLD", oldVideoId: A });
  assert.deepEqual(actions, [
    { action: "ACTION_MOVE_VIDEO_BEFORE", setVideoId: "NEW", movedSetVideoIdSuccessor: "OLD" },
    { action: "ACTION_REMOVE_VIDEO", setVideoId: "OLD", removedVideoId: A }
  ]);
});
