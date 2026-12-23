// Edição de playlist PELA INTERFACE, com escritas reais na conta (opt-in, autorizado pelo usuário).
// Playlists PRIVADAS temporárias "YiMusic teste *" criadas e apagadas no fim (e sobras); curtida desfeita no fim.
// Uso: node tests/e2e/m3-ui-live.mjs <exe-debug> <dataDir> <legacyDir>
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { silence } from "./audio.mjs";

if (process.env.YIMUSIC_E2E_LIVE !== "1") {
  console.error("m3-ui-live escreve na conta real; rode com YIMUSIC_E2E_LIVE=1 e dados temporários.");
  process.exit(2);
}

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9351;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const A = "BSTsnWoslP4";
const B = "JhulBGMA7G4";
const C = "mrTQ0Buu2Us";
const LIKE_CANDIDATES = ["Rgrt_8mXrK8", "Jb6gcoR266U", "khnokW3Mw24"];
const stamp = new Date().toLocaleTimeString("pt-BR").replace(/:/g, "");
const NAME = `YiMusic teste ui ${stamp}`;
const IMPORT_NAME = `YiMusic teste import ${stamp}`;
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
for (let i = 0; i < 80 && !t; i++) {
  await sleep(500);
  try {
    t = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page");
  } catch {}
}
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const P = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (P.has(d.id)) {
    P.get(d.id)(d);
    P.delete(d.id);
  }
};
const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
const call = (cmd, args = {}) => js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => ({ok: true, v}), e => ({ok: false, e}))`);
const waitFor = async (expr, ms = 20000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(250);
  }
  return null;
};
const click = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
const clickText = (sel, t) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(t)})); if (!e) return false; e.click(); return true; })()`);
const setValue = (sel, v, proto = "HTMLInputElement") => js(`(() => { const i = document.querySelector(${JSON.stringify(sel)}); if (!i) return false; Object.getOwnPropertyDescriptor(${proto}.prototype, "value").set.call(i, ${JSON.stringify(v)}); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
const rowTitles = () => js(`[...document.querySelectorAll(".playlist-detail-view .track-row-title-text")].map(e => e.textContent)`);
const rightClickRow = (title) => js(`(() => { const e = [...document.querySelectorAll(".playlist-detail-view .top-track-row")].find(r => r.textContent.includes(${JSON.stringify(title)})); if (!e) return false; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); return true; })()`);
const toast = () => js(`[...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | ")`);
const readPl = async (pid) => (await call("ytm_playlist", { id: pid })).v;
const waitPl = async (pid, cond, tries = 15) => {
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
const waitInLibrary = async (title) => {
  for (let i = 0; i < 30; i++) {
    const lib = await call("ytm_library");
    const pl = lib.ok && lib.v.playlists.find((p) => p.title === title);
    if (pl) return pl;
    await sleep(4000);
  }
  return null;
};
const reloadUi = async () => {
  await send("Page.reload");
  await sleep(1500);
  return waitFor(`!!document.querySelector(".playerbar")`, 30000);
};
const openFromSidebar = async (title) => {
  await waitFor(`[...document.querySelectorAll(".playlists-list .playlist-item")].some(p => p.textContent.includes(${JSON.stringify(title)}))`, 30000);
  await clickText(".playlists-list .playlist-item", title);
  return waitFor(`document.querySelector(".detail-title")?.textContent === ${JSON.stringify(title)} && document.querySelectorAll(".playlist-detail-view .top-track-row").length > 0`, 30000);
};

await waitFor(`!!document.querySelector(".playerbar")`, 30000);
await sleep(2000);
let pid = null;
let likedId = null;
try {
  await setValue(".desktop-search-box input", "queen bohemian rhapsody");
  await waitFor(`document.querySelectorAll(".search-view .top-track-row").length > 0`);
  const firstTitle = await js(`document.querySelector(".search-view .track-row-title-text").textContent`);
  await js(`(() => { const e = document.querySelector(".search-view .top-track-row"); const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); })()`);
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Adicionar à playlist");
  await waitFor(`!!document.querySelector(".atp-new")`);
  await click(".atp-new");
  await waitFor(`!!document.querySelector(".atp-new-form input")`);
  await setValue(".atp-new-form input", NAME);
  await click(".atp-new-form button[type=submit]");
  const created = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("criada") ? t : null; })()`);
  check("UI: criar playlist nova com a faixa", !!created && !(await js(`!!document.querySelector(".atp-card")`)), created || (await toast()));
  const pl = await waitInLibrary(NAME);
  check("criada aparece na biblioteca da conta", !!pl, pl?.id);
  if (!pl) throw new Error("sem playlist");
  pid = pl.id;
  await call("ytm_playlist_add", { playlistId: pid, videoId: B });
  await waitPl(pid, (p) => p.tracks.length >= 2);

  await setValue(".desktop-search-box input", "");
  check("UI recarregada", !!(await reloadUi()));
  check("abre pelo menu lateral", !!(await openFromSidebar(NAME)), `${(await rowTitles())?.length} faixas`);
  const titles0 = await rowTitles();
  await rightClickRow(titles0[0]);
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Adicionar à playlist");
  await waitFor(`[...document.querySelectorAll(".atp-item")].some(b => b.textContent.includes(${JSON.stringify(NAME)}))`, 30000);
  await clickText(".atp-item", NAME);
  const dup = await waitFor(`document.querySelector(".atp-confirm")?.textContent || null`);
  check("UI: mesma faixa → pergunta duplicata", !!dup && /já está/.test(dup), dup);
  await clickText(".atp-confirm-actions button", "Adicionar de novo");
  const again = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("Adicionada a") ? t : null; })()`);
  check("UI: Adicionar de novo", !!again, again);
  const pl2 = await waitPl(pid, (p) => p.tracks.some((t) => (t.copies || 1) === 2));
  check("conta: 2 cópias e repetidas = 1", pl2?.duplicates === 1, `repetidas ${pl2?.duplicates}`);

  await clickText(".nav-item", "Início");
  await openFromSidebar(NAME);
  const dupBtn = await waitFor(`document.querySelector(".detail-dedupe-btn")?.textContent || null`, 30000);
  check("UI: botão Remover repetidas (1)", !!dupBtn && dupBtn.includes("(1)"), dupBtn);
  await click(".detail-dedupe-btn");
  await clickText(".detail-dedupe-confirm button", "Remover");
  const dd = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("repetida") ? t : null; })()`);
  check("UI: repetidas removidas", !!dd && dd.includes("1 cópia"), dd);
  check("UI: botão some depois", !!(await waitFor(`!document.querySelector(".detail-dedupe-btn")`, 30000)));

  const before = await rowTitles();
  const victim = before.at(-1);
  await rightClickRow(victim);
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Remover desta playlist");
  const removed = await waitFor(`!!document.querySelector(".app-toast-action")`);
  check("UI: remover → aviso com Desfazer", removed, await toast());
  check("UI: linha sai da lista", !!(await waitFor(`![...document.querySelectorAll(".playlist-detail-view .track-row-title-text")].some(e => e.textContent === ${JSON.stringify(victim)})`, 30000)));
  await click(".app-toast-action");
  check("UI: Desfazer devolve a faixa", !!(await waitFor(`[...document.querySelectorAll(".playlist-detail-view .track-row-title-text")].some(e => e.textContent === ${JSON.stringify(victim)})`, 40000)));

  const order = await rowTitles();
  const target = order[0];
  await rightClickRow(target);
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Substituir");
  await waitFor(`!!document.querySelector(".atp-filter input")`);
  await setValue(".atp-filter input", "daft punk get lucky");
  await js(`document.querySelector("form.atp-filter").requestSubmit()`);
  await waitFor(`[...document.querySelectorAll(".atp-item .atp-item-title")].some(e => /get lucky/i.test(e.textContent))`, 30000);
  const pickedTitle = await js(`[...document.querySelectorAll(".atp-item .atp-item-title")].find(e => /get lucky/i.test(e.textContent)).textContent`);
  await js(`[...document.querySelectorAll(".atp-item")].find(b => /get lucky/i.test(b.textContent)).click()`);
  const rep = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("trocada por") ? t : null; })()`, 30000);
  check("UI: substituir → aviso", !!rep, rep);
  const after = await waitFor(`(() => { const t = [...document.querySelectorAll(".playlist-detail-view .track-row-title-text")].map(e => e.textContent); return t[0] === ${JSON.stringify(pickedTitle)} ? t : null; })()`, 40000);
  check("UI: a nova ficou na posição da antiga", !!after, after ? after.join(" | ") : JSON.stringify(await rowTitles()));

  await clickText(".detail-actions-row button", "Editar");
  await waitFor(`!!document.querySelector(".playlist-edit-form input")`);
  await setValue(".playlist-edit-form input", `${NAME} renomeada`);
  await setValue(".playlist-edit-form textarea", "teste da UI do port Rust", "HTMLTextAreaElement");
  await click(".playlist-edit-form button[type=submit]");
  check("UI: Playlist atualizada", !!(await waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent === "Playlist atualizada")`, 30000)));
  const renamed = await waitPl(pid, (p) => p.name.endsWith("renomeada"));
  check("conta: nome e descrição novos", renamed?.name.endsWith("renomeada") && renamed?.description === "teste da UI do port Rust", `${renamed?.name} / ${renamed?.description}`);

  const m3u = join(dataDir, "import.m3u8");
  writeFileSync(m3u, `#EXTM3U\n#PLAYLIST:${IMPORT_NAME}\n#EXTINF:1,x\nhttps://music.youtube.com/watch?v=${A}\nhttps://youtu.be/${C}\nlinha qualquer\n`);
  const doc = await send("DOM.getDocument");
  const node = await send("DOM.querySelector", { nodeId: doc.result.root.nodeId, selector: "#playlist-import-input" });
  await send("DOM.setFileInputFiles", { nodeId: node.result.nodeId, files: [m3u] });
  const imp = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("criada com 2 músicas") ? t : null; })()`, 30000);
  check("UI: importar .m3u8 cria playlist com 2", !!imp, imp || (await toast()));

  const liked = await call("ytm_liked");
  const likedIds = new Set(liked.ok ? liked.v.tracks.map((x) => x.id) : []);
  likedId = LIKE_CANDIDATES.find((x) => !likedIds.has(x));
  if (likedId) {
    await setValue(".desktop-search-box input", `https://music.youtube.com/watch?v=${likedId}`);
    await waitFor(`!!document.querySelector(".search-view .top-track-row")`, 30000);
    await click(".search-view .top-track-row .track-row-like-btn");
    check("UI: curtir → aviso", !!(await waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent === "Adicionado às curtidas")`)));
    let seen = false;
    for (let i = 0; i < 10 && !seen; i++) {
      await sleep(2000);
      const l = await call("ytm_liked");
      seen = l.ok && l.v.tracks.some((x) => x.id === likedId);
    }
    check("conta: curtida chegou", seen);
    await click(".search-view .top-track-row .track-row-like-btn");
    check("UI: descurtir → aviso", !!(await waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent === "Removido das curtidas")`)));
  }

  await setValue(".desktop-search-box input", "");
  await openFromSidebar(`${NAME} renomeada`).catch(() => null);
  if (await js(`document.querySelector(".detail-title")?.textContent.endsWith("renomeada")`)) {
    await clickText(".detail-actions-row button", "Excluir");
    await waitFor(`!!document.querySelector(".detail-dedupe-confirm")`);
    await clickText(".detail-dedupe-confirm button", "Excluir playlist");
    const gone = await waitFor(`(() => { const t = [...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | "); return t.includes("excluída") && !!document.querySelector(".library-view") ? t : null; })()`, 30000);
    check("UI: excluir → volta à Biblioteca", !!gone, gone);
    if (gone) pid = null;
  } else {
    check("UI: excluir (menu lateral ainda sem o nome novo)", false, "apagada no cleanup");
  }
} catch (err) {
  check("roteiro sem exceção", false, String(err));
} finally {
  if (likedId) {
    const l = await call("ytm_liked");
    if (l.ok && l.v.tracks.some((x) => x.id === likedId)) await call("ytm_like", { id: likedId, like: false });
    let gone = false;
    for (let i = 0; i < 10 && !gone; i++) {
      const l2 = await call("ytm_liked");
      gone = l2.ok && !l2.v.tracks.some((x) => x.id === likedId);
      if (!gone) await sleep(2000);
    }
    check("curtidas como antes", gone);
  }
  if (pid) await call("ytm_playlist_delete", { playlistId: pid });
  let importGone = !results.some((r) => r.startsWith("PASS UI: importar"));
  for (let i = 0; i < 30; i++) {
    const lib = await call("ytm_library");
    const left = lib.ok ? lib.v.playlists.filter((p) => p.title.startsWith("YiMusic teste")) : [];
    for (const p of left) {
      await call("ytm_playlist_delete", { playlistId: p.id });
      if (p.title === IMPORT_NAME) importGone = true;
    }
    if (importGone && !left.length && i >= 2) break;
    await sleep(5000);
  }
  const final = await call("ytm_library");
  const remaining = final.ok ? final.v.playlists.filter((p) => p.title.startsWith("YiMusic teste")).length : -1;
  check("sem sobras na biblioteca", remaining === 0, `${final.ok ? final.v.playlists.length : "?"} cartões`);
  child.kill();
  console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
  process.exit(0);
}
