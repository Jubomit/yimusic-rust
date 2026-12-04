// M6 no app Rust: baixa 10 faixas (lote, menu da faixa e "Baixar ao ouvir"), confere os arquivos (cabeçalho de
// áudio, tamanho coerente com a duração: nada de anúncio), capa e letra; cancelar, erro com retry, cota (remove a
// mais antiga e preserva a tocando), reabrir, tocar offline com EQ/espectro e seek, protocolo local, bloqueio,
// exportar letra, limpar tudo e pânico. Dados em pasta temporária; a sessão vem da cópia do app atual (só leitura).
// Uso: node tests/e2e/m6-downloads.mjs <exe-debug> <tmpBase> <legacyDir>
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync, existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const [exe, base, legacyDir] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

async function cdp(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const P = new Map();
  const errors = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (P.has(d.id)) {
      P.get(d.id)(d);
      P.delete(d.id);
    } else if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails?.exception?.description || "exceção");
    else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") errors.push(d.params.args.map((a) => a.value ?? a.description).join(" "));
  };
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  await send("Runtime.enable");
  const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
  const waitFor = async (expr, ms = 20000) => {
    const t0 = Date.now();
    while (Date.now() - t0 < ms) {
      const v = await js(expr);
      if (v) return v;
      await sleep(300);
    }
    return null;
  };
  return { ws, send, js, waitFor, errors, close: () => ws.close() };
}

async function findTarget(port, pred, tries = 100) {
  for (let i = 0; i < tries; i++) {
    try {
      const t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(pred);
      if (t) return t;
    } catch {}
    await sleep(300);
  }
  return null;
}

async function launch(dataDir, port, playerPort) {
  const env = {
    ...process.env,
    YIMUSIC_DATA_DIR: dataDir,
    YIMUSIC_LEGACY_DIR: legacyDir,
    YIMUSIC_TEST_NO_REVOKE: "1",
    YIMUSIC_PLAYER_DEBUG_PORT: String(playerPort),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, YIMUSIC_MAIN_DEBUG_PORT: String(port)
  };
  const child = spawn(exe, [], { env, stdio: "ignore" });
  const t = await findTarget(port, (x) => x.type === "page" && x.url.includes("tauri"));
  const page = await cdp(t.webSocketDebuggerUrl);
  const call = (cmd, args = {}) => page.js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => ({ ok: true, v }), e => ({ ok: false, e }))`);
  const click = (sel) => page.js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
  const clickText = (sel, tx) => page.js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(tx)})); if (!e) return false; e.click(); return true; })()`);
  const nav = (title) => page.js(`(() => { const b = [...document.querySelectorAll(".nav-item")].find(x => x.title === ${JSON.stringify(title)}); if (!b) return false; b.click(); return true; })()`);
  return { child, ...page, call, click, clickText, nav, playerPort, kill: async () => { page.close(); child.kill(); await sleep(2000); } };
}

const WEBM = Buffer.from([0x1a, 0x45, 0xdf, 0xa3, 0x9f, 0x42, 0x86, 0x81, 0x01, 0x42, 0xf7, 0x81, 0x01, 0x42]);
const isAudio = (buf) => (buf[0] === 0x1a && buf[1] === 0x45 && buf[2] === 0xdf && buf[3] === 0xa3) || buf.toString("latin1", 4, 8) === "ftyp";
const dlState = async (app) => (await app.call("downloads_list")).v;

const dir = join(base, "m6");
try {
  rmSync(dir, { recursive: true, force: true });
  const dl = join(dir, "downloads");
  mkdirSync(join(dl, "audio"), { recursive: true });
  const FAKE_OLD = "zzzzzzzzzz1";
  const FAKE_NEWER = "zzzzzzzzzz2";
  for (const id of [FAKE_OLD, FAKE_NEWER]) writeFileSync(join(dl, "audio", `${id}.webm`), WEBM);
  const fake = (id, gb, at) => ({ id, title: `Falsa ${id}`, artist: "Teste", artists: [], album: "", duration: 60, preciseDuration: 60, lkfs: null, mimeType: "audio/webm", ext: "webm", bytes: gb * 1024 ** 3, hasCover: false, hasLyrics: false, color: "", secondaryColor: "", remoteCover: "", downloadedAt: at });
  writeFileSync(join(dl, "index.json"), JSON.stringify({ version: 1, tracks: [fake(FAKE_OLD, 5, 1000), fake(FAKE_NEWER, 6, 2000)] }));
  writeFileSync(join(dir, "state.json"), JSON.stringify({ downloads_quota_gb: 0 }));

  let app = await launch(dir, 9381, 9391);
  check("app aberto com a conta", !!(await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000)));

  await app.nav("Configurações");
  check("cota salva aparece (Ilimitado)", !!(await app.waitFor(`document.querySelector('select[aria-label="Limite de espaço dos downloads em GB"]')?.selectedOptions[0]?.textContent === "Ilimitado"`)));
  await app.call("player_load", { videoId: FAKE_OLD, autoplay: false });
  await sleep(1500);
  await app.js(`(() => { const s = document.querySelector('select[aria-label="Limite de espaço dos downloads em GB"]'); s.value = "10"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await sleep(1500);
  let st = await dlState(app);
  const ids = st.tracks.map((t) => t.id);
  check("cota 10 GB: removeu a outra e preservou a tocando (mesmo sendo a mais antiga)", ids.includes(FAKE_OLD) && !ids.includes(FAKE_NEWER) && !existsSync(join(dl, "audio", `${FAKE_NEWER}.webm`)), ids.join(","));
  check("cota salva no state.json", JSON.parse(readFileSync(join(dir, "state.json"), "utf8")).downloads_quota_gb === 10);
  await app.call("player_cmd", { kind: "pause" });
  await app.call("downloads_remove", { id: FAKE_OLD });
  check("remover: arquivos apagados", !existsSync(join(dl, "audio", `${FAKE_OLD}.webm`)) && (await dlState(app)).tracks.length === 0);

  await app.nav("Downloads Offline");
  check("tela Downloads vazia", !!(await app.waitFor(`document.querySelector(".downloads-view .empty-state-box")?.textContent.includes("Nenhuma música baixada ainda")`)));

  const pick = [];
  for (const q of ["daft punk", "the weeknd", "coldplay"]) {
    const r = await app.call("ytm_search", { query: q });
    for (const t of r.v?.tracks || []) {
      if (t.duration > 90 && t.duration < 330 && !pick.some((p) => p.id === t.id)) pick.push(t);
    }
    if (pick.length >= 14) break;
  }
  check("faixas para o teste", pick.length >= 12, String(pick.length));
  const bulk = pick.slice(0, 8);
  const viaMenu = pick[8];
  const viaAuto = pick[9];
  const toCancel = pick[10];

  await app.js(`window.__dlSeen = []; window.__TAURI__.event.listen("downloads:state", (e) => { for (const q of e.payload.queue) window.__dlSeen.push(q.status + ":" + Math.round(q.progress * 100)); })`);
  const added = await app.call("downloads_add", { tracks: bulk });
  check("lote: 8 na fila", added.ok && added.v.added === 8, JSON.stringify(added.e || added.v.added));
  const again = await app.call("downloads_add", { tracks: bulk.slice(0, 2) });
  check("repetida não duplica", again.ok && again.v.added === 0 && again.v.skipped === 2);
  check("fila aparece na tela", !!(await app.waitFor(`document.querySelectorAll(".downloads-queue-item").length >= 7`)));
  check("status 'Preparando'/'Baixando' na fila", !!(await app.waitFor(`[...document.querySelectorAll(".downloads-queue-status")].some(s => /Preparando|Baixando/.test(s.textContent))`, 40000)));

  await app.js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(viaMenu.title + " " + viaMenu.artist)}); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  const row = await app.waitFor(`(() => { const r = [...document.querySelectorAll(".search-view .top-track-row")].find(r => r.querySelector(".track-row-title-text")?.textContent === ${JSON.stringify(viaMenu.title)}); if (!r) return false; const b = r.getBoundingClientRect(); r.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: b.left + 40, clientY: b.top + 10 })); return true; })()`, 20000);
  const menuOk = row && (await app.waitFor(`!!document.querySelector(".track-menu")`)) && (await app.clickText(".track-menu button", "Baixar para ouvir offline"));
  check("menu da faixa: Baixar para ouvir offline", !!menuOk && !!(await app.waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent.startsWith("Baixando “"))`)));
  await app.js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ""); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);

  await app.call("downloads_add", { tracks: [toCancel] });
  const canc = await app.call("downloads_cancel", { id: toCancel.id });
  check("cancelar: sai da fila", canc.ok && !canc.v.queue.some((q) => q.id === toCancel.id));

  const ghost = { id: "aaaaaaaaaaa", title: "Inexistente", artist: "Teste" };
  await app.call("downloads_add", { tracks: [ghost] });

  const want = new Set(bulk.map((t) => t.id));
  const t0 = Date.now();
  let done = false;
  while (Date.now() - t0 < 8 * 60_000) {
    st = await dlState(app);
    if ([...want].every((id) => st.tracks.some((t) => t.id === id)) && st.tracks.length >= 9) { done = true; break; }
    await sleep(2000);
  }
  const stuck = st.queue.filter((q) => want.has(q.id)).map((q) => `${q.title}: ${q.status} ${q.error}`);
  check("9 faixas baixadas", done, `${st.tracks.length} em ${Math.round((Date.now() - t0) / 1000)} s ${stuck.join(" | ")}`);
  const seen = await app.js(`window.__dlSeen`);
  check("progresso pelo evento (preparing → downloading %)", seen.some((s) => s.startsWith("preparing")) && seen.some((s) => /^downloading:[1-9]/.test(s)), `${seen.length} eventos`);
  const g = await app.waitFor(`window.__TAURI__.core.invoke("downloads_list").then(s => s.queue.find(q => q.id === "aaaaaaaaaaa" && q.retrying) || null)`, 60000);
  check("erro: retry automático agendado", !!g && g.retrying && g.retryAttempt === 1 && g.retryInSeconds > 0 && g.error.length > 0, JSON.stringify(g && { s: g.status, e: g.error, r: g.retryInSeconds }));
  await app.nav("Downloads Offline");
  check("erro: tela mostra 'Tentando de novo'", !!(await app.waitFor(`[...document.querySelectorAll(".downloads-queue-status")].some(s => s.textContent.startsWith("Tentando de novo em"))`)));
  await app.call("downloads_cancel", { id: ghost.id });

  const index = JSON.parse(readFileSync(join(dl, "index.json"), "utf8"));
  let filesOk = true;
  let notAd = true;
  const detail = [];
  for (const e of index.tracks) {
    const f = join(dl, "audio", `${e.id}.${e.ext}`);
    const buf = readFileSync(f);
    if (!isAudio(buf) || buf.length !== e.bytes || !["webm", "m4a"].includes(e.ext)) filesOk = false;
    const src = pick.find((p) => p.id === e.id);
    if (e.bytes < e.preciseDuration * 6000 || (src && Math.abs(e.preciseDuration - src.duration) > 3)) notAd = false;
    detail.push(`${e.ext} ${(e.bytes / 1e6).toFixed(1)}MB ${e.preciseDuration.toFixed(0)}s`);
  }
  check("áudio: cabeçalho WebM/M4A e tamanho do índice", filesOk && index.tracks.length === 9, detail.slice(0, 3).join(", "));
  check("nenhum anúncio salvo (tamanho e duração da faixa pedida)", notAd);
  check("extensão bate com o tipo salvo", index.tracks.every((e) => (e.ext === "m4a") === e.mimeType.includes("mp4")), [...new Set(index.tracks.map((e) => e.mimeType.split(";")[0]))].join(","));
  const covers = readdirSync(join(dl, "covers"));
  const coverOk = covers.length >= 8 && covers.every((c) => { const b = readFileSync(join(dl, "covers", c)); return b[0] === 0xff && b[1] === 0xd8 && b.length < 200_000; });
  check("capas JPEG salvas", coverOk, `${covers.length}`);
  const lyr = existsSync(join(dl, "lyrics")) ? readdirSync(join(dl, "lyrics")) : [];
  check("letras salvas em JSON", lyr.length >= 3 && lyr.every((f) => Array.isArray(JSON.parse(readFileSync(join(dl, "lyrics", f), "utf8")).lines)), `${lyr.length}`);
  const raw = readFileSync(join(dl, "index.json"), "utf8");
  check("índice sem URL assinada nem cookie", !/googlevideo|pot=|SAPISID|__Secure/.test(raw));
  check("sem .part/.tmp sobrando", !readdirSync(join(dl, "audio")).some((f) => f.endsWith(".part") || f.endsWith(".tmp")));

  await app.nav("Downloads Offline");
  check("tela: 9 músicas salvas e tamanho", !!(await app.waitFor(`/^9 músicas salvas • [0-9,]+ MB ocupados$/.test(document.querySelector(".downloads-view .detail-stats span")?.textContent || "")`)), await app.js(`document.querySelector(".downloads-view .detail-stats span")?.textContent`));
  check("selo 'Disponível offline' nas linhas", (await app.js(`document.querySelectorAll(".downloads-view .track-downloaded-badge").length`)) >= 9);
  const capaLocal = await app.js(`new Promise((ok) => { const src = [...document.querySelectorAll(".downloads-view img")].map(i => i.src).find(s => s.startsWith("http://yimusic-media.localhost/cover/")); if (!src) return ok("sem capa local"); const i = new Image(); i.onload = () => ok("ok"); i.onerror = () => ok("erro"); i.src = src; })`);
  check("capa local carrega na UI (protocolo)", capaLocal === "ok", capaLocal);
  const audioMain = await app.js(`new Promise((ok) => { const a = new Audio("http://yimusic-media.localhost/audio/${bulk[0].id}"); a.onloadedmetadata = () => ok("tocou"); a.onerror = () => ok("negado"); setTimeout(() => ok("timeout"), 5000); })`);
  check("áudio local negado para a janela principal", audioMain === "negado", audioMain);

  await app.click(".downloads-auto-toggle");
  check("Baixar ao ouvir: ligado e salvo", !!(await app.waitFor(`document.querySelector(".downloads-auto-toggle")?.classList.contains("active")`)) && (await sleep(800), JSON.parse(readFileSync(join(dir, "state.json"), "utf8")).auto_download === true));
  await app.js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(viaAuto.title + " " + viaAuto.artist)}); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await app.waitFor(`(() => { const r = [...document.querySelectorAll(".search-view .top-track-row")].find(r => r.querySelector(".track-row-title-text")?.textContent === ${JSON.stringify(viaAuto.title)}); if (!r) return false; r.click(); return true; })()`, 20000);
  const playingAuto = await app.waitFor(`document.querySelector(".main-play-btn")?.getAttribute("aria-label") === "Pausar"`, 30000);
  const known = JSON.stringify([...(await dlState(app)).tracks.map((t) => t.id), ghost.id]);
  const autoNew = `window.__TAURI__.core.invoke("downloads_list").then(s => { const k = new Set(${known}); return [...s.queue, ...s.tracks].find(x => !k.has(x.id))?.id || null; })`;
  const autoId = playingAuto && (await app.waitFor(autoNew, 45000));
  check("Baixar ao ouvir: entra na fila depois de ~20 s tocando", !!autoId);
  const autoDone = autoId && (await app.waitFor(`window.__TAURI__.core.invoke("downloads_list").then(s => s.tracks.some(t => t.id === ${JSON.stringify(autoId)}))`, 120000));
  check("10 faixas baixadas", !!autoDone && (await dlState(app)).tracks.length === 10);
  await app.click(".downloads-auto-toggle");
  await app.call("player_cmd", { kind: "pause" });
  await app.js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ""); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await sleep(500);

  const withLyrics = index.tracks.find((e) => existsSync(join(dl, "lyrics", `${e.id}.json`)));
  const cached = await app.call("downloads_lyrics", { id: withLyrics.id });
  check("letra lida do download", cached.ok && cached.v?.lines?.length > 0);
  const exp = await app.call("downloads_export_lyrics", { videoId: withLyrics.id, title: "Nome/Com:Barra", artist: "X", offset: 0.5 });
  check("exportar letra: arquivo .lrc/.txt com nome seguro", exp.ok && /^Nome Com Barra\.(lrc|txt)$/.test(exp.v.fileName) && exp.v.content.length > 20, exp.v?.fileName);
  const badDl = await app.call("downloads_remove", { id: "../../x" });
  check("id inválido recusado", !badDl.ok && badDl.e.code === "invalid");
  const errsA = app.errors.filter((e) => !/favicon/i.test(e));
  check("console limpo (1ª abertura)", errsA.length === 0, errsA.slice(0, 3).join(" | "));
  await app.kill();

  app = await launch(dir, 9382, 9392);
  await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000);
  st = await app.waitFor(`window.__TAURI__.core.invoke("downloads_list").then(s => s.tracks.length === 10 ? s : null)`);
  check("reabrir: 10 faixas continuam", !!st);
  const target = st.tracks.find((t) => t.duration > 150) || st.tracks[0];
  await app.call("player_cmd", { kind: "eq", value: [6, 0, 0, 0, 6] });
  await app.nav("Downloads Offline");
  await app.waitFor(`document.querySelectorAll(".downloads-view .top-track-row").length >= 10`);
  await app.js(`(() => { const r = [...document.querySelectorAll(".downloads-view .top-track-row")].find(r => r.querySelector(".track-row-title-text")?.textContent === ${JSON.stringify(target.title)}); r.click(); })()`);
  const tp = await findTarget(9392, (x) => x.type === "page" && x.url.startsWith("http://yimusic-media.localhost/player"), 60);
  check("player abriu a página local", !!tp, tp?.url);
  const playing = await app.waitFor(`document.querySelector(".main-play-btn")?.getAttribute("aria-label") === "Pausar"`, 20000);
  check("tocando offline", !!playing);
  if (tp) {
    const pp = await cdp(tp.webSocketDebuggerUrl);
    const range = await pp.js(`fetch("/audio/${target.id}", { headers: { Range: "bytes=0-99" } }).then(r => r.status + " " + r.headers.get("content-range") + " " + r.headers.get("content-length"))`);
    check("áudio local: 206 com Content-Range", /^206 bytes 0-99\/\d+ 100$/.test(range), range);
    const bad = await pp.js(`fetch("/audio/${target.id}", { headers: { Range: "bytes=999999999-" } }).then(r => r.status)`);
    check("range inválido: 416", bad === 416, String(bad));
    const big = await pp.js(`fetch("/audio/${target.id}", { headers: { Range: "bytes=0-" } }).then(r => Number(r.headers.get("content-length")))`);
    check("fatias de até 2 MB", big > 0 && big <= 2 * 1024 * 1024, String(big));
    await pp.waitFor(`location.search === "?v=${target.id}" && (document.querySelector("video")?.currentTime || 0) > 1`, 20000);
    const t1 = Date.now();
    await app.call("player_cmd", { kind: "seek", value: 120 });
    const sought = await pp.waitFor(`(() => { const v = document.querySelector("video"); return v && v.currentTime >= 119.5 && v.currentTime < 125 && !v.seeking && v.readyState >= 3; })()`, 5000);
    check("seek offline instantâneo", !!sought, `${Date.now() - t1} ms`);
    pp.close();
  }
  await app.call("player_cmd", { kind: "visualizer", value: true });
  const spec = await app.js(`new Promise((ok) => { let n = 0, max = 0; window.__TAURI__.event.listen("player:spectrum", (e) => { n++; max = Math.max(max, ...e.payload); }); setTimeout(() => ok({ n, max }), 2500); })`);
  check("espectro chegando da faixa offline", spec.n > 10 && spec.max > 0, JSON.stringify(spec));
  await app.call("player_cmd", { kind: "visualizer", value: false });
  const tm = await app.js(`document.querySelector(".playerbar .time-display")?.textContent`);
  check("UI acompanha o tempo depois do seek", /^2:0\d/.test(tm || ""), tm);
  await app.call("player_cmd", { kind: "pause" });

  await app.send("Network.enable");
  await app.send("Network.emulateNetworkConditions", { offline: true, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
  check("sem conexão: aviso na tela Downloads", !!(await app.waitFor(`document.querySelector(".downloads-offline-banner")?.textContent.includes("Sem conexão")`, 5000)));
  await app.send("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });

  await app.call("security_set_pin", { pin: "segredo1", currentPin: null });
  await app.call("security_lock");
  await sleep(500);
  const lockedList = await app.call("downloads_list");
  check("bloqueado: downloads recusados", !lockedList.ok && lockedList.e.code === "locked");
  const lockedCover = await app.js(`new Promise((ok) => { const i = new Image(); i.onload = () => ok("carregou"); i.onerror = () => ok("negado"); i.src = "http://yimusic-media.localhost/cover/${target.id}?t=" + Date.now(); })`);
  check("bloqueado: capa local negada", lockedCover === "negado", lockedCover);
  await app.call("security_unlock", { pin: "segredo1" });
  await app.call("security_remove_pin", { currentPin: "segredo1" });

  await app.nav("Downloads Offline");
  await app.waitFor(`document.querySelectorAll(".downloads-view .top-track-row").length >= 10`);
  await app.clickText(".downloads-view .hero-shuffle-btn", "Limpar tudo");
  await app.waitFor(`!!document.querySelector(".downloads-view .detail-dedupe-confirm")`);
  await app.clickText(".downloads-view .detail-dedupe-confirm button", "Apagar downloads");
  const cleared = await app.waitFor(`document.querySelector(".downloads-view .empty-state-box")?.textContent.includes("Nenhuma música baixada ainda")`, 15000);
  check("limpar tudo: tela vazia e pasta sem áudio", !!cleared && readdirSync(join(dl, "audio")).length === 0, readdirSync(join(dl, "audio")).join(","));

  await app.call("downloads_add", { tracks: [pick[11]] });
  await sleep(4000);
  const hadWorker = existsSync(join(dir, "local", "webview-downloader"));
  const panic = await app.call("auth_panic_purge");
  await sleep(6000);
  check("pânico: pasta de downloads apagada", panic.ok && !existsSync(dl));
  check("pânico: perfil da janela de captura apagado", hadWorker && !existsSync(join(dir, "local", "webview-downloader")), `antes=${hadWorker}`);
  const errsB = app.errors.filter((e) => !/favicon/i.test(e));
  check("console limpo (2ª abertura)", errsB.length === 0, errsB.slice(0, 3).join(" | "));
  await app.kill();
} catch (e) {
  check("execução", false, e.stack);
} finally {
  rmSync(dir, { recursive: true, force: true });
  const pass = results.filter((r) => r.startsWith("PASS")).length;
  console.log(`\n${pass}/${results.length} PASS`);
  process.exit(pass === results.length ? 0 : 1);
}
