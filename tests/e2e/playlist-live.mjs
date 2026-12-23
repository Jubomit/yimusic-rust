// Escritas reais na conta (opt-in, como react/tests/e2e/playlist.live.mjs): playlist PRIVADA temporária
// "YiMusic teste <hora>" criada e apagada no fim (e sobras "YiMusic teste *"); curtir e descurtir uma faixa
// que não estava nas curtidas. Uso: node tests/e2e/playlist-live.mjs <exe> <dataDir> <legacyDir>
import { spawn } from "node:child_process";
import { silence } from "./audio.mjs";

if (process.env.YIMUSIC_E2E_LIVE !== "1") {
  console.error("playlist-live escreve na conta real; rode com YIMUSIC_E2E_LIVE=1 e dados temporários.");
  process.exit(2);
}

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9343, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const A = "BSTsnWoslP4";
const V = "fJ9rUzIMcZQ";
const B = "JhulBGMA7G4";
const C = "mrTQ0Buu2Us";
const LIKE_CANDIDATES = ["Rgrt_8mXrK8", "Jb6gcoR266U", "khnokW3Mw24"];
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

silence(dataDir);
const child = spawn(exe, [], {
  env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT) },
  stdio: "ignore"
});
let t;
for (let i = 0; i < 60 && !t; i++) { await sleep(500); try { t = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page"); } catch {} }
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const P = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (P.has(d.id)) { P.get(d.id)(d); P.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const call = async (cmd, args = {}) => {
  const r = await send("Runtime.evaluate", { awaitPromise: true, returnByValue: true, expression: `window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => ({ok: true, v}), e => ({ok: false, e}))` });
  return r.result.result.value;
};
const until = async (pid, cond, tries = 12) => {
  let last = null;
  for (let i = 0; i < tries; i++) {
    const r = await call("ytm_playlist", { id: pid });
    if (r.ok) {
      last = r.v;
      if (cond(r.v)) return r.v;
    }
    await sleep(2500);
  }
  return last;
};
const copies = (pl, vid) => pl?.tracks.find((x) => x.id === vid)?.set_video_ids.length || 0;
await sleep(2500);

let pid = null;
let likedId = null;
try {
  const name = `YiMusic teste ${new Date().toLocaleTimeString("pt-BR")}`;
  const created = await call("ytm_playlist_create", { title: name, videoIds: [A] });
  check("criar playlist privada com 1 faixa", created.ok, created.ok ? created.v : JSON.stringify(created.e));
  if (!created.ok) throw new Error("sem playlist");
  pid = created.v;
  const pl0 = await until(pid, (p) => copies(p, A) === 1);
  check("playlist nova lida, editável, com a faixa", pl0?.editable && copies(pl0, A) === 1, `${pl0?.tracks.length} faixas`);

  const dupExact = await call("ytm_playlist_add", { playlistId: pid, videoId: A });
  check("adicionar a mesma faixa → duplicata", !dupExact.ok && dupExact.e.duplicate && !dupExact.e.version, dupExact.e?.message);
  const dupVersion = await call("ytm_playlist_add", { playlistId: pid, videoId: V });
  check("adicionar o videoclipe → outra versão", !dupVersion.ok && dupVersion.e.duplicate && dupVersion.e.version, dupVersion.e?.message);

  const addB = await call("ytm_playlist_add", { playlistId: pid, videoId: B });
  check("adicionar faixa nova", addB.ok, addB.ok ? "" : JSON.stringify(addB.e));
  const dupB = await call("ytm_playlist_add", { playlistId: pid, videoId: B });
  check("repetir logo depois → duplicata (cache do app, sem esperar a leitura)", !dupB.ok && dupB.e.duplicate, dupB.e?.message);
  const forceB = await call("ytm_playlist_add", { playlistId: pid, videoId: B, force: true });
  check("adicionar de novo com force", forceB.ok, forceB.ok ? "" : JSON.stringify(forceB.e));
  const pl1 = await until(pid, (p) => copies(p, B) === 2);
  check("2 cópias de B, repetidas = 1", copies(pl1, B) === 2 && pl1.duplicates === 1, `cópias ${copies(pl1, B)}, repetidas ${pl1?.duplicates}`);

  const dd = await call("ytm_playlist_dedupe", { playlistId: pid });
  check("remover repetidas", dd.ok && dd.v === 1, dd.ok ? `removidas ${dd.v}` : JSON.stringify(dd.e));
  const pl2 = await call("ytm_playlist", { id: pid });
  check("logo depois: a cópia removida não volta na leitura", pl2.ok && copies(pl2.v, B) === 1, `cópias ${copies(pl2.v, B)}`);
  const dd2 = await call("ytm_playlist_dedupe", { playlistId: pid });
  check("2º remover repetidas não remove nada", dd2.ok && dd2.v === 0, dd2.ok ? `removidas ${dd2.v}` : JSON.stringify(dd2.e));

  const orderBefore = (await until(pid, (p) => p.tracks.length === 2)).tracks.map((x) => x.id);
  const rep = await call("ytm_playlist_replace", { playlistId: pid, oldVideoId: A, newVideoId: C });
  check("substituir A por C", rep.ok, rep.ok ? JSON.stringify(rep.v) : JSON.stringify(rep.e));
  const pl3 = await until(pid, (p) => p.tracks.some((x) => x.id === C) && !p.tracks.some((x) => x.id === A));
  const orderAfter = pl3?.tracks.map((x) => x.id) || [];
  const expected = orderBefore.map((x) => (x === A ? C : x));
  check("C ficou na posição de A", JSON.stringify(orderAfter) === JSON.stringify(expected), `antes ${orderBefore.join(",")} depois ${orderAfter.join(",")}`);
  const repSame = await call("ytm_playlist_replace", { playlistId: pid, oldVideoId: C, newVideoId: C });
  check("substituir por ela mesma é recusado", !repSame.ok, repSame.e?.message);
  const repDup = await call("ytm_playlist_replace", { playlistId: pid, oldVideoId: C, newVideoId: B });
  check("substituir pela que já está → duplicata", !repDup.ok && repDup.e.duplicate, repDup.e?.message);

  const rm = await call("ytm_playlist_remove", { playlistId: pid, videoId: B });
  check("remover faixa", rm.ok, rm.ok ? "" : JSON.stringify(rm.e));
  const pl4 = await call("ytm_playlist", { id: pid });
  check("logo depois a faixa removida não aparece", pl4.ok && !pl4.v.tracks.some((x) => x.id === B));
  const rm2 = await call("ytm_playlist_remove", { playlistId: pid, videoId: B });
  check("remover de novo → 'já não está'", !rm2.ok && /já não está/.test(rm2.e.message), rm2.e?.message);

  const up = await call("ytm_playlist_update", { playlistId: pid, title: `${name} renomeada`, description: "teste do port Rust" });
  check("renomear e editar descrição", up.ok, up.ok ? "" : JSON.stringify(up.e));
  const pl5 = await until(pid, (p) => p.name.endsWith("renomeada"));
  check("nome novo lido", pl5?.name.endsWith("renomeada"), pl5?.name);

  const liked = await call("ytm_liked");
  const likedIds = new Set(liked.ok ? liked.v.tracks.map((x) => x.id) : []);
  likedId = LIKE_CANDIDATES.find((x) => !likedIds.has(x));
  if (liked.ok && likedId) {
    const lk = await call("ytm_like", { id: likedId, like: true });
    check("curtir", lk.ok, lk.ok ? likedId : JSON.stringify(lk.e));
    let seen = false;
    for (let i = 0; i < 10 && !seen; i++) {
      await sleep(2000);
      const l = await call("ytm_liked");
      seen = l.ok && l.v.tracks.some((x) => x.id === likedId);
    }
    check("aparece nas curtidas", seen);
  } else {
    check("curtir (sem candidata fora das curtidas)", false, liked.ok ? "todas já curtidas" : JSON.stringify(liked.e));
  }
} catch (err) {
  check("roteiro sem exceção", false, String(err));
} finally {
  if (likedId) {
    const un = await call("ytm_like", { id: likedId, like: false });
    let gone = false;
    for (let i = 0; i < 10 && !gone && un.ok; i++) {
      await sleep(2000);
      const l = await call("ytm_liked");
      gone = l.ok && !l.v.tracks.some((x) => x.id === likedId);
    }
    check("descurtir (curtidas como antes)", un.ok && gone, un.ok ? "" : JSON.stringify(un.e));
  }
  if (pid) {
    const del = await call("ytm_playlist_delete", { playlistId: pid });
    check("apagar a playlist temporária", del.ok, del.ok ? pid : JSON.stringify(del.e));
  }
  const lib = await call("ytm_library");
  const leftovers = lib.ok ? lib.v.playlists.filter((p) => p.title.startsWith("YiMusic teste") && p.id !== pid) : [];
  for (const p of leftovers) await call("ytm_playlist_delete", { playlistId: p.id });
  if (leftovers.length) console.log(`sobras apagadas: ${leftovers.map((p) => p.id).join(", ")}`);
  child.kill();
  console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
  process.exit(0);
}
