// E2E real da correção de adição. Cria apenas playlists PRIVADAS com prefixo
// único e apaga somente os IDs criados pelo processo.
// Uso: YIMUSIC_E2E_LIVE=1 node tests/e2e/playlist-fix-live.mjs <exe> <dataDir> <legacyDir>
import { spawn } from "node:child_process";

if (process.env.YIMUSIC_E2E_LIVE !== "1") {
  console.error("Refusing real writes without YIMUSIC_E2E_LIVE=1");
  process.exit(2);
}

const [exe, dataDir, legacyDir] = process.argv.slice(2);
if (!exe || !dataDir || !legacyDir) {
  console.error("Usage: node playlist-fix-live.mjs <exe> <dataDir> <legacyDir>");
  process.exit(2);
}

const PORT = 9363;
const A = "BSTsnWoslP4";
const V = "fJ9rUzIMcZQ";
const B = "JhulBGMA7G4";
const C = "mrTQ0Buu2Us";
const stamp = `${Date.now()}`;
const NAME = `YiMusic teste fix ${stamp}`;
const VERSION_NAME = `YiMusic teste fix version ${stamp}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const created = new Set();
let pid = null;
let versionPid = null;
let versionSet = null;
let versionListed = null;
let uiVideoId = null;

const check = (name, ok, extra = "") => {
  const line = `${ok ? "PASS" : "FAIL"} ${name}${extra ? ` — ${extra}` : ""}`;
  results.push(line);
  console.log(line);
};

process.env.YIMUSIC_TEST_MUTE = "1";
const child = spawn(exe, [], {
  env: {
    ...process.env,
    YIMUSIC_DATA_DIR: dataDir,
    YIMUSIC_LEGACY_DIR: legacyDir,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
  },
  stdio: "ignore",
});

let target;
for (let i = 0; i < 80 && !target; i++) {
  await sleep(500);
  try {
    target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json())
      .find((x) => x.type === "page");
  } catch {}
}
if (!target) {
  child.kill();
  throw new Error("WebView2 CDP target not found");
}

const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.onopen = resolve;
  ws.onerror = reject;
});
let id = 0;
const pending = new Map();
ws.onmessage = (message) => {
  const data = JSON.parse(message.data);
  if (pending.has(data.id)) {
    pending.get(data.id)(data);
    pending.delete(data.id);
  }
};
const send = (method, params = {}) => new Promise((resolve) => {
  const next = ++id;
  pending.set(next, resolve);
  ws.send(JSON.stringify({ id: next, method, params }));
});
const js = async (expression) =>
  (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }))
    .result?.result?.value;
const call = (cmd, args = {}) => Promise.race([
  js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => ({ok: true, v}), e => ({ok: false, e}))`),
  sleep(20000).then(() => ({ ok: false, e: { message: "timeout" } })),
]);
const waitFor = async (expression, ms = 20000) => {
  const started = Date.now();
  while (Date.now() - started < ms) {
    const value = await js(expression);
    if (value) return value;
    await sleep(250);
  }
  return null;
};
const click = (selector) => js(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) return false; e.click(); return true; })()`);
const clickText = (selector, text) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find(x => x.textContent.includes(${JSON.stringify(text)})); if (!e) return false; e.click(); return true; })()`);
const rowTitles = () => js(`[...document.querySelectorAll(".playlist-detail-view .track-row-title-text")].map(e => e.textContent)`);
const rightClickRow = (title) => js(`(() => { const e = [...document.querySelectorAll(".playlist-detail-view .top-track-row")].find(r => r.textContent.includes(${JSON.stringify(title)})); if (!e) return false; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); return true; })()`);
const copies = (playlist, videoId) =>
  playlist?.tracks.find((x) => x.id === videoId)?.set_video_ids.length || 0;
const hasSet = (playlist, setId) =>
  playlist?.tracks.some((x) => x.set_video_ids.includes(setId)) || false;
const until = async (playlistId, condition, tries = 16) => {
  let last = null;
  for (let i = 0; i < tries; i++) {
    const response = await call("ytm_playlist", { id: playlistId });
    if (response.ok) {
      last = response.v;
      if (condition(last)) return last;
    }
    await sleep(2500);
  }
  return last;
};
const readWithRetry = async (playlistId, condition, tries = 8) => {
  let last = null;
  for (let i = 0; i < tries; i++) {
    last = await call("ytm_playlist", { id: playlistId });
    if (last?.ok && condition(last.v)) return last;
    await sleep(2500);
  }
  return last;
};
const openFromSidebar = async (title) => {
  await waitFor(`[...document.querySelectorAll(".playlists-list .playlist-item")].some(p => p.textContent.includes(${JSON.stringify(title)}))`, 30000);
  await clickText(".playlists-list .playlist-item", title);
  return waitFor(`document.querySelector(".detail-title")?.textContent === ${JSON.stringify(title)} && document.querySelectorAll(".playlist-detail-view .top-track-row").length > 0`, 30000);
};
const openDuplicate = async (title, playlistName) => {
  await rightClickRow(title);
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Adicionar à playlist");
  await waitFor(`[...document.querySelectorAll(".atp-item")].some(b => b.textContent.includes(${JSON.stringify(playlistName)}))`, 30000);
  await clickText(".atp-item", playlistName);
  return waitFor(`document.querySelector(".atp-confirm")?.textContent || null`);
};
const track = (videoId, title) => ({
  id: videoId,
  title,
  artist: "E2E",
  kind: "song",
  duration: 1,
  cover: "",
});

const ready = await waitFor(`!!document.querySelector(".playerbar")`, 60000);
if (!ready) {
  ws.close();
  child.kill();
  throw new Error("UI não iniciou");
}

try {
  const preflight = await call("ytm_library");
  check("sessão real acessível", preflight.ok, preflight.ok ? "" : JSON.stringify(preflight.e));
  if (!preflight.ok) throw new Error("sessão indisponível");
  const collision = preflight.v.playlists.some((p) => p.title === NAME || p.title === VERSION_NAME);
  check("nenhuma colisão com playlists do teste", !collision);
  if (collision) throw new Error("nome de teste já existe");

  const createdPrimary = await call("ytm_playlist_create", { title: NAME, videoIds: [A] });
  check("criar playlist privada primária", createdPrimary.ok, createdPrimary.ok ? createdPrimary.v : JSON.stringify(createdPrimary.e));
  if (!createdPrimary.ok) throw new Error("falha ao criar playlist primária");
  pid = createdPrimary.v;
  created.add(pid);
  const initial = await until(pid, (p) => copies(p, A) === 1 && p.editable);
  check("playlist primária legível e editável", !!initial && copies(initial, A) === 1 && initial.editable);

  const addB = await call("ytm_playlist_add", { playlistId: pid, videoId: B });
  check("add sem Track mantém compatibilidade e retorna set", addB.ok && !!addB.v?.setVideoId && !!addB.v?.listedVideoId, addB.ok ? JSON.stringify(addB.v) : JSON.stringify(addB.e));
  if (!addB.ok) throw new Error("falha no add B");
  const duplicateB = await call("ytm_playlist_add", { playlistId: pid, videoId: B });
  check("re-add imediato detecta pendente", !duplicateB.ok && duplicateB.e?.duplicate, duplicateB.e?.message);

  const removed = await call("ytm_playlist_remove", {
    playlistId: pid,
    videoId: B,
    setVideoId: addB.v.setVideoId,
  });
  check("remover pendente recém-adicionado", removed.ok, removed.ok ? "" : JSON.stringify(removed.e));
  const afterRemove = await call("ytm_playlist", { id: pid });
  check("remoção não ressuscita overlay", afterRemove.ok && copies(afterRemove.v, B) === 0);

  const readd = await call("ytm_playlist_add", {
    playlistId: pid,
    videoId: B,
    track: track(B, "E2E B"),
  });
  check("re-add após remoção não é falsa duplicata", readd.ok && !!readd.v?.setVideoId, readd.ok ? JSON.stringify(readd.v) : JSON.stringify(readd.e));
  if (!readd.ok) throw new Error("falha no re-add B");
  const forced = await call("ytm_playlist_add", {
    playlistId: pid,
    videoId: B,
    track: track(B, "E2E B"),
    force: true,
  });
  check("force add cria set distinto", forced.ok && forced.v?.setVideoId !== readd.v?.setVideoId, forced.ok ? JSON.stringify(forced.v) : JSON.stringify(forced.e));
  const twoCopies = await until(pid, (p) => copies(p, B) === 2);
  check("duas cópias visíveis", copies(twoCopies, B) === 2, `cópias ${copies(twoCopies, B)}`);
  await sleep(5000);
  let deduped = await call("ytm_playlist_dedupe", { playlistId: pid });
  if (!deduped?.ok || deduped.v !== 1) {
    await sleep(65000);
    deduped = await call("ytm_playlist_dedupe", { playlistId: pid });
  }
  check("dedupe remove uma cópia real", deduped?.ok && deduped.v === 1, deduped?.ok ? String(deduped.v) : JSON.stringify(deduped?.e));

  const createdVersion = await call("ytm_playlist_create", { title: VERSION_NAME, videoIds: [A] });
  check("criar playlist de contraparte", createdVersion.ok, createdVersion.ok ? createdVersion.v : JSON.stringify(createdVersion.e));
  if (!createdVersion.ok) throw new Error("falha ao criar playlist de contraparte");
  versionPid = createdVersion.v;
  created.add(versionPid);
  await until(versionPid, (p) => copies(p, A) === 1 && p.editable);
  const counterpart = await call("ytm_playlist_add", {
    playlistId: versionPid,
    videoId: V,
    track: track(V, "E2E version"),
    force: true,
  });
  const counterpartDiff = counterpart.ok && counterpart.v.listedVideoId !== V;
  check("contraparte retorna id listado, set e metadado quando o id muda",
    counterpart.ok && !!counterpart.v?.setVideoId && !!counterpart.v?.listedVideoId &&
      (!counterpartDiff || !!counterpart.v?.listedAs),
    counterpart.ok ? JSON.stringify(counterpart.v) : JSON.stringify(counterpart.e));
  if (!counterpart.ok) throw new Error("falha ao adicionar contraparte");
  versionSet = counterpart.v.setVideoId;
  versionListed = counterpart.v.listedVideoId;
  const counterpartVisible = await call("ytm_playlist", { id: versionPid });
  check("contraparte aparece com o set retornado", counterpartVisible.ok && hasSet(counterpartVisible.v, versionSet));

  const replaced = await call("ytm_playlist_replace", {
    playlistId: pid,
    oldVideoId: A,
    newVideoId: C,
  });
  check("replace continua funcionando", replaced.ok, replaced.ok ? JSON.stringify(replaced.v) : JSON.stringify(replaced.e));
  const afterReplace = await until(pid, (p) => p.tracks.some((x) => x.id === C) && !p.tracks.some((x) => x.id === A));
  check("replace confirma C no lugar de A", !!afterReplace);

  await send("Page.reload");
  await sleep(1500);
  await waitFor(`!!document.querySelector(".playerbar")`, 30000);
  check("abrir playlist pela UI", !!(await openFromSidebar(NAME)));
  const titles = await rowTitles();
  const uiTarget = afterReplace?.tracks.find((x) => x.title === titles[0]) || afterReplace?.tracks[0];
  uiVideoId = uiTarget?.id || null;
  if (!uiVideoId) throw new Error("alvo da UI não identificado");
  const duplicateText = await openDuplicate(titles[0], NAME);
  check("diálogo de duplicata na UI", !!duplicateText && duplicateText.includes("já está"), duplicateText);
  await clickText(".atp-confirm-actions button", "Mostrar na playlist");
  const highlighted = await waitFor(`document.querySelector(".playlist-detail-view .top-track-row.is-highlighted")?.textContent || null`, 5000);
  check("Mostrar na playlist rola e destaca a linha", !!highlighted, highlighted);

  const duplicateAgain = await openDuplicate(titles[0], NAME);
  check("fluxo de force-add continua disponível", !!duplicateAgain);
  await clickText(".atp-confirm-actions button", "Adicionar de novo");
  const toast = await waitFor(`[...document.querySelectorAll(".app-toast span")].map(s => s.textContent).join(" | ")`, 5000);
  check("force-add pela UI mostra sucesso", !!toast && toast.includes("Adicionada a"), toast);
  console.log("Aguardando 125 s para expirar overlays e conferir o servidor real...");
  await sleep(125000);
  const primaryConfirmed = (p) => {
    const replaceOk = p.tracks.some((x) => x.id === C) && !p.tracks.some((x) => x.id === A);
    const dedupeOk = uiVideoId === B || copies(p, B) === 1;
    return replaceOk && dedupeOk && copies(p, uiVideoId) === 2;
  };
  const rawPrimary = await readWithRetry(pid, primaryConfirmed);
  check("servidor real mantém replace, dedupe e force-add na UI após TTL",
    rawPrimary?.ok && primaryConfirmed(rawPrimary.v),
    rawPrimary?.ok ? `alvo=${uiVideoId} cópias=${copies(rawPrimary.v, uiVideoId)} B=${copies(rawPrimary.v, B)}` : JSON.stringify(rawPrimary?.e));
  const versionConfirmed = (p) => hasSet(p, versionSet) &&
    p.tracks.some((x) => x.id === versionListed && x.set_video_ids.includes(versionSet));
  const rawVersion = await readWithRetry(versionPid, versionConfirmed);
  check("servidor real confirma set e id listado da contraparte após TTL",
    rawVersion?.ok && versionConfirmed(rawVersion.v),
    rawVersion?.ok ? JSON.stringify(rawVersion.v.tracks.map((x) => ({ id: x.id, sets: x.set_video_ids }))) : JSON.stringify(rawVersion?.e));
} catch (error) {
  check("roteiro sem exceção", false, String(error));
} finally {
  if (created.size) await sleep(10000);
  for (const playlistId of created) {
    const deleted = await call("ytm_playlist_delete", { playlistId });
    if (!deleted?.ok) console.log(`INFO delete ${playlistId}: ${JSON.stringify(deleted?.e)}`);
  }
  if (created.size) {
    let remaining = -1;
    for (let i = 0; i < 12; i++) {
      const library = await call("ytm_library");
      if (library.ok) {
        remaining = library.v.playlists.filter((p) => created.has(p.id)).length;
        if (remaining === 0) break;
      }
      await sleep(2500);
    }
    check("nenhuma playlist criada permanece", remaining === 0, String(remaining));
  }
  ws.close();
  child.kill();
  const passed = results.filter((r) => r.startsWith("PASS")).length;
  console.log(`\n${passed}/${results.length} PASS`);
  process.exit(passed === results.length ? 0 : 1);
}
