// M4: reprodução real pelo player oculto (CDP na janela principal). Só leitura na conta.
// Toca, pausa, retoma, avança pelo teclado, próxima, fim de faixa automático, espectro, anterior,
// e sessão retomada pausada depois de fechar e abrir o app de novo.
// Uso: node tests/e2e/m4-play.mjs <exe-debug> <dataDir> <legacyDir>
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9353;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

async function launch() {
  const child = spawn(exe, [], {
    env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT) },
    stdio: "ignore"
  });
  let t;
  for (let i = 0; i < 80 && !t; i++) {
    await sleep(500);
    try {
      t = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page" && x.url.includes("tauri"));
    } catch {}
  }
  const ws = new WebSocket(t.webSocketDebuggerUrl);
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
  };
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
  await send("Runtime.enable");
  return { child, js, errors };
}

const app = await launch();
let { js } = app;
const waitFor = async (expr, ms = 20000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(250);
  }
  return null;
};
const LISTEN = `(async () => { window.__st = null; window.__spec = 0; window.__specMax = 0;
  await window.__TAURI__.event.listen("player:state", (e) => { window.__st = e.payload; });
  await window.__TAURI__.event.listen("player:spectrum", (e) => { window.__spec++; window.__specMax = Math.max(window.__specMax, ...e.payload); });
  await window.__TAURI__.core.invoke("player_cmd", { kind: "visualizer", value: true });
  return true; })()`;
const st = () => js(`window.__st`);
const title = () => js(`document.querySelector(".player-title")?.textContent || ""`);
const playBtn = () => js(`document.querySelector(".main-play-btn")?.getAttribute("aria-label")`);
const key = (k) => js(`(() => { const s = document.querySelector(".timeline-track-wrapper"); s.focus(); s.dispatchEvent(new KeyboardEvent("keydown", { key: ${JSON.stringify(k)}, bubbles: true })); return true; })()`);

try {
  await waitFor(`!!document.querySelector(".playerbar")`, 30000);
  check("conta confirmada", !!(await waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 30000)));
  await js(LISTEN);
  await js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "daft punk get lucky"); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  await waitFor(`document.querySelectorAll(".search-view .top-tracks-table .top-track-row").length > 3`);
  const first = await js(`document.querySelector(".search-view .top-tracks-table .track-row-title-text").textContent`);
  await js(`document.querySelector(".search-view .top-tracks-table .top-track-row .track-row-hit").click()`);
  const playing = await waitFor(`window.__st && window.__st.playing && window.__st.currentTime > 2 ? window.__st : null`, 40000);
  check("toca de verdade (estado do player oculto)", !!playing, playing ? `${playing.videoId} ${playing.currentTime.toFixed(1)}s de ${playing.duration.toFixed(0)}s` : JSON.stringify(await st()));
  check("barra: título e botão Pausar", (await title()) === first && (await playBtn()) === "Pausar", `${await title()}`);
  const t1 = (await st()).currentTime;
  await sleep(2000);
  const t2 = (await st()).currentTime;
  check("tempo andando", t2 - t1 > 1.4, `${t1.toFixed(1)} → ${t2.toFixed(1)}`);
  check("espectro chegando com som", (await js(`window.__spec`)) > 20 && (await js(`window.__specMax`)) > 0, `${await js(`window.__spec`)} quadros, pico ${await js(`window.__specMax`)}`);
  check("linha tocando com as barrinhas", await js(`!!document.querySelector(".top-track-row.is-active .mini-bars-playing")`));

  await js(`document.querySelector(".main-play-btn").click()`);
  const paused = await waitFor(`window.__st && !window.__st.playing ? window.__st : null`, 5000);
  const tp = paused?.currentTime ?? -1;
  await sleep(1500);
  check("pausa", !!paused && Math.abs((await st()).currentTime - tp) < 0.3 && (await playBtn()) === "Reproduzir");
  await js(`document.querySelector(".main-play-btn").click()`);
  check("retoma", !!(await waitFor(`window.__st && window.__st.playing && window.__st.currentTime > ${tp + 0.5}`, 8000)));

  const before = (await st()).currentTime;
  await key("ArrowRight");
  check("seta → avança 5 s", !!(await waitFor(`window.__st && window.__st.currentTime >= ${before + 4}`, 5000)), `${before.toFixed(1)} → ${(await st()).currentTime.toFixed(1)}`);

  const id1 = (await st()).videoId;
  await js(`document.querySelector('button[title="Próxima Faixa"]').click()`);
  const s2 = await waitFor(`window.__st && window.__st.videoId !== ${JSON.stringify(id1)} && window.__st.playing && window.__st.currentTime > 1 ? window.__st : null`, 40000);
  check("próxima faixa toca", !!s2, s2 ? `${s2.videoId} — ${await title()}` : JSON.stringify(await st()));

  const id2 = (await st()).videoId;
  await key("End");
  const s3 = await waitFor(`window.__st && window.__st.videoId !== ${JSON.stringify(id2)} && window.__st.playing && window.__st.currentTime > 0.5 ? window.__st : null`, 40000);
  check("fim da faixa avança sozinho", !!s3, s3 ? `${s3.videoId} — ${await title()}` : JSON.stringify(await st()));

  await sleep(5000);
  await js(`document.querySelector('button[title="Faixa Anterior"]').click()`);
  check("anterior com > 4 s volta ao começo", !!(await waitFor(`window.__st && window.__st.currentTime < 3`, 6000)));
  await js(`document.querySelector('button[title="Faixa Anterior"]').click()`);
  check("anterior de novo vai para a faixa anterior", !!(await waitFor(`window.__st && window.__st.videoId === ${JSON.stringify(id2)} && window.__st.playing`, 40000)));

  {
    const cur = await st();
    const presses = Math.max(0, Math.floor((cur.duration - 25 - cur.currentTime) / 15));
    for (let i = 0; i < presses; i++) {
      await js(`(() => { const s = document.querySelector(".timeline-track-wrapper"); s.focus(); s.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", shiftKey: true, bubbles: true })); return true; })()`);
      await sleep(150);
    }
    const idA = (await st()).videoId;
    await js(`(async () => { window.__endAt = 0; window.__nextAt = 0; await window.__TAURI__.event.listen("player:state", (e) => {
      const s = e.payload; if (s.videoId === ${JSON.stringify(idA)} && s.ended && !window.__endAt) window.__endAt = performance.now();
      if (s.videoId !== ${JSON.stringify(idA)} && s.playing && s.currentTime > 0 && !window.__nextAt) window.__nextAt = performance.now(); }); })()`);
    const done = await waitFor(`window.__endAt && window.__nextAt ? Math.round(window.__nextAt - window.__endAt) : null`, 60000);
    check("fim natural com a próxima pré-carregada", done !== null && done < 2500, done !== null ? `próxima tocando ${done} ms depois do fim — ${await title()}` : JSON.stringify(await st()));
  }

  await js(`(() => { document.activeElement?.blur(); window.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", key: "ArrowDown", ctrlKey: true, bubbles: true })); return true; })()`);
  await sleep(1200);
  const prefs = JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).prefs || {};
  check("volume salvo nas preferências", Math.abs(prefs.volume - 0.75) < 0.011, `volume ${prefs.volume}`);

  await sleep(6000);
  const savedTitle = await title();
  const savedTime = (await st()).currentTime;
  check("console sem erro", app.errors.length === 0, app.errors.slice(0, 2).join(" | "));
  app.child.kill();
  await sleep(2500);
  const app2 = await launch();
  js = app2.js;
  await waitFor(`!!document.querySelector(".playerbar")`, 30000);
  await waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 30000);
  await js(LISTEN);
  const restored = await waitFor(`(() => { const t = document.querySelector(".player-title")?.textContent; return t && t !== "Nada tocando" ? t : null; })()`, 15000);
  check("sessão: faixa restaurada pausada", restored === savedTitle && (await playBtn()) === "Reproduzir", restored);
  const shownTime = await js(`document.querySelector(".time-display")?.textContent`);
  check("sessão: tempo salvo na barra", shownTime !== "0:00", `${shownTime} (salvo ~${savedTime.toFixed(0)} s)`);
  await sleep(3000);
  check("sessão: nada toca sozinho", !(await js(`window.__st && window.__st.playing`)));
  await js(`document.querySelector(".main-play-btn").click()`);
  const resumed = await waitFor(`window.__st && window.__st.playing && window.__st.currentTime > 2 ? window.__st : null`, 40000);
  check("Play retoma de onde parou", !!resumed && Math.abs(resumed.currentTime - savedTime) < 15, resumed ? `${resumed.currentTime.toFixed(1)} s` : JSON.stringify(await js(`window.__st`)));
  await js(`document.querySelector(".main-play-btn").click()`);
  check("console sem erro (2ª abertura)", app2.errors.length === 0, app2.errors.slice(0, 2).join(" | "));
  app2.child.kill();
} catch (err) {
  check("roteiro sem exceção", false, String(err));
  app.child.kill();
}
console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
process.exit(0);
