// M4 parte 2: equalizador (preset, banda, pré-amp, presets do usuário, efeito audível no espectro),
// Configurações de reprodução, timer de desligar (fim da faixa) e teclas de mídia vindas da página do player.
// Só leitura na conta. Uso: node tests/e2e/m4-eq.mjs <exe-debug> <dataDir> <legacyDir>
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9357;
const PLAYER_PORT = 9358;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

const child = spawn(exe, [], {
  env: {
    ...process.env,
    YIMUSIC_DATA_DIR: dataDir,
    YIMUSIC_LEGACY_DIR: legacyDir,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT),
    YIMUSIC_PLAYER_DEBUG_PORT: String(PLAYER_PORT)
  },
  stdio: "ignore"
});
async function connect(port, filter) {
  let t;
  for (let i = 0; i < 100 && !t; i++) {
    await sleep(300);
    try {
      t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(filter);
    } catch {}
  }
  if (!t) return null;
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
  await send("Runtime.enable");
  const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
  return { js, errors };
}
const main = await connect(PORT, (x) => x.type === "page" && x.url.includes("tauri"));
const js = main.js;
const waitFor = async (expr, ms = 20000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(250);
  }
  return null;
};
const prefs = () => JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).prefs || {};
const clickText = (sel, t) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(t)})); if (!e) return false; e.click(); return true; })()`);
const setRange = (sel, v) => js(`(() => { const i = document.querySelector(${JSON.stringify(sel)}); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(String(v))}); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
const bassRatio = (ms) => js(`new Promise(async (ok) => { let lo = 0, mid = 0, n = 0;
  const un = await window.__TAURI__.event.listen("player:spectrum", (e) => { const d = e.payload; lo += (d[0] + d[1]) / 2; mid += d.slice(6, 13).reduce((a, b) => a + b, 0) / 7; n++; });
  setTimeout(() => { un(); ok(n ? { ratio: lo / Math.max(1, mid), n } : null); }, ${ms}); })`);

try {
  await waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 30000);
  await js(`(async () => { window.__st = null; await window.__TAURI__.event.listen("player:state", (e) => { window.__st = e.payload; }); })()`);
  await js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "daft punk get lucky"); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await waitFor(`document.querySelectorAll(".search-view .top-tracks-table .top-track-row").length > 3`);
  await js(`document.querySelector(".search-view .top-tracks-table .top-track-row .track-row-hit").click()`);
  check("tocando", !!(await waitFor(`window.__st && window.__st.playing && window.__st.currentTime > 3`, 40000)));
  // O espectro só é enviado com o visualizador ligado (settings.visualizer).
  await js(`window.__TAURI__.core.invoke("player_cmd", { kind: "visualizer", value: true })`);

  await js(`document.querySelector('button[title="Equalizador DSP"]').click()`);
  check("abre o equalizador", !!(await waitFor(`!!document.querySelector(".eq-modal-card")`)), `${await js(`document.querySelectorAll(".eq-vertical-range").length`)} bandas`);
  const energy = (ms) => js(`new Promise(async (ok) => { let sum = 0, n = 0;
    const un = await window.__TAURI__.event.listen("player:spectrum", (e) => { sum += e.payload.reduce((a, b) => a + b, 0); n++; });
    setTimeout(() => { un(); ok(n ? sum / n : null); }, ${ms}); })`);
  const before = await energy(3000);
  await setRange(".eq-preamp-range", -12);
  await sleep(500);
  const low = await energy(3000);
  check("pré-amp -12 dB derruba o som (cadeia Web Audio ativa)", before && low !== null && low < before * 0.85, `energia ${before?.toFixed(0)} → ${low?.toFixed(0)}`);
  await setRange(".eq-preamp-range", 0);
  const flat = await bassRatio(3000);
  await js(`(() => { const r = document.querySelectorAll(".eq-vertical-range"); for (const i of [r[0], r[1]]) { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "-12"); i.dispatchEvent(new Event("input", { bubbles: true })); } return true; })()`);
  await sleep(500);
  const cut = await bassRatio(3000);
  check("cortar 60/250 Hz baixa os graves", flat && cut && cut.ratio < flat.ratio * 0.95, `graves/médios ${flat?.ratio.toFixed(2)} → ${cut?.ratio.toFixed(2)}`);
  await clickText(".presets-grid .preset-btn", "Bass Boost");
  await sleep(900);
  check("preset ativo marcado e salvo", (await js(`document.querySelector(".presets-grid .preset-btn.active")?.textContent`))?.includes("Bass") && prefs().eqPreset === "bassBoost", JSON.stringify(prefs().eqGains));
  await setRange(".eq-vertical-range", -6);
  await sleep(900);
  check("mexer numa banda vira personalizado", prefs().eqPreset === "custom" && prefs().eqGains[0] === -6, JSON.stringify(prefs().eqGains));
  await setRange(".eq-preamp-range", 3.5);
  await sleep(900);
  check("pré-amp salvo", prefs().eqPreamp === 3.5, `${await js(`document.querySelector(".eq-preamp-meta .eq-gain-val").textContent`)}`);
  await js(`document.querySelector(".eq-save-preset-toggle").click()`);
  await waitFor(`!!document.querySelector(".eq-save-form input")`);
  await setRange(".eq-save-form input", "Teste e2e");
  await js(`document.querySelector(".eq-save-form").requestSubmit()`);
  check("salvar preset do usuário", !!(await waitFor(`[...document.querySelectorAll(".preset-custom-apply")].some(b => b.textContent === "Teste e2e")`)));
  await sleep(900);
  check("preset do usuário salvo com ganhos e pré-amp", (prefs().customEqPresets || []).some((p) => p.name === "Teste e2e" && p.preamp === 3.5 && p.gains[0] === -6) && prefs().eqPreset.startsWith("user:"));
  await clickText(".presets-grid .preset-btn", "Plano");
  await sleep(900);
  check("plano zera pré-amp", prefs().eqPreamp === 0 && prefs().eqGains.every((g) => g === 0));
  await clickText(".preset-custom-apply", "Teste e2e");
  await sleep(900);
  check("aplicar preset do usuário traz o pré-amp", prefs().eqPreamp === 3.5);
  await js(`document.querySelector(".preset-custom-del").click()`);
  await sleep(900);
  check("excluir preset do usuário", (prefs().customEqPresets || []).length === 0 && prefs().eqPreset === "custom");
  await js(`document.querySelector(".eq-reset-btn").click()`);
  await js(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))`);
  check("Esc fecha o equalizador", !!(await waitFor(`!document.querySelector(".eq-modal-card")`)));

  await js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  await waitFor(`document.querySelectorAll(".st-switch input").length >= 4`);
  const toggle = (label) => js(`(() => { const i = document.querySelector('.st-switch input[aria-label="${label}"]'); i.click(); return i.checked; })()`);
  await toggle("Compressor de áudio");
  await toggle("Normalizar volume");
  await toggle("Continuar com músicas parecidas");
  await toggle("Pausar histórico de reprodução");
  await sleep(600);
  const p = prefs();
  check("Configurações salvas", p.compressor === true && p.normalize === false && p.autoRadio === false && p.historyEnabled === false, JSON.stringify({ c: p.compressor, n: p.normalize, r: p.autoRadio, h: p.historyEnabled }));
  for (const l of ["Compressor de áudio", "Normalizar volume", "Continuar com músicas parecidas", "Pausar histórico de reprodução"]) await toggle(l);

  const pl = await connect(PLAYER_PORT, (x) => x.type === "page" && x.url.includes("music.youtube.com"));
  const media = (action) => pl.js(`window.__TAURI_INTERNALS__.invoke("player_media_action", { action: ${JSON.stringify(action)} }).then(() => "ok", (e) => String(e))`);
  check("página do player alcança só os comandos dela", (await pl.js(`window.__TAURI_INTERNALS__.invoke("ytm_library").then(() => "liberado", (e) => "negado")`)) === "negado");
  await media("pause");
  check("tecla Pausar (mídia) pausa o app", !!(await waitFor(`document.querySelector(".main-play-btn")?.getAttribute("aria-label") === "Reproduzir" && window.__st && !window.__st.playing`, 6000)));
  await media("play");
  check("tecla Play (mídia) retoma", !!(await waitFor(`window.__st && window.__st.playing`, 8000)));
  const idBefore = (await js(`window.__st`)).videoId;
  await media("next");
  check("tecla Próxima (mídia)", !!(await waitFor(`window.__st && window.__st.videoId !== ${JSON.stringify(idBefore)} && window.__st.playing`, 40000)));
  check("ação desconhecida é ignorada", (await media("explode")) === "ok" && (await js(`window.__st.playing`)));

  await js(`(() => { const s = document.querySelector(".st-select"); s.value = "15"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  check("timer 15 min mostra o que falta", !!(await waitFor(`document.querySelector(".st-select option:checked")?.textContent === "Pausa em 15 min"`, 4000)));
  await js(`(() => { const s = document.querySelector(".st-select"); s.value = "track"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  const pl2 = await connect(PLAYER_PORT, (x) => x.type === "page" && x.url.includes("music.youtube.com"));
  const idTimer = (await js(`window.__st`)).videoId;
  await js(`(() => { const s = document.querySelector(".timeline-track-wrapper"); s.focus(); s.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true })); })()`);
  const stopped = await waitFor(`window.__st && window.__st.ended ? true : null`, 20000);
  const toastSeen = await waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent === "Timer: reprodução pausada")`, 3000);
  await sleep(4000);
  const after = await js(`window.__st`);
  check("timer fim da faixa: para e não segue a fila", !!stopped && after.videoId === idTimer && !after.playing && (await js(`document.querySelector(".main-play-btn").getAttribute("aria-label")`)) === "Reproduzir", `${after.videoId}`);
  check("aviso do timer", !!toastSeen);
  check("timer volta a Desligado", (await js(`document.querySelector(".st-select").value`)) === "off");
  void pl2;
  check("console sem erro", main.errors.length === 0, main.errors.slice(0, 2).join(" | "));
} catch (err) {
  check("roteiro sem exceção", false, String(err));
} finally {
  child.kill();
  console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
  process.exit(0);
}
