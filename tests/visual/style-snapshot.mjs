// Captura de estilos computados no app real (CDP do WebView2), para provar que
// uma mudança de CSS não mexeu onde não devia. Compare duas capturas com
// tests/visual/style-diff.mjs.
//
// Uso: node tests/visual/style-snapshot.mjs <exe> <dataDir> <saida> [legacyDir]
//   exe       build debug com a UI embutida (cargo tauri build --debug --no-bundle)
//   dataDir   pasta temporária (YIMUSIC_DATA_DIR); fora do repositório
//   saida     recebe <tela>/<tema>.png e <tela>/<tema>.json, mais report.txt
//   legacyDir sessão para importar (YIMUSIC_LEGACY_DIR). Sem ela o app abre no
//             login e só as telas sem sessão são capturadas.
// Com sessão as capturas têm dados da conta: a saída fica fora do repositório.
// O conteúdo dinâmico (feeds, capas) muda entre execuções; o diff de estilos
// casa elementos pelo caminho, então telas com listas de tamanho diferente
// aparecem como elementos a mais/a menos.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { silence } from "../e2e/audio.mjs";

const [exe, dataDir, outDir, legacyDir] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("uso: node tests/visual/style-snapshot.mjs <exe> <dataDir> <saida> [legacyDir]");
  process.exit(2);
}
mkdirSync(outDir, { recursive: true });
const THEMES = ["dark", "light", "oled", "sunset"];
const [W, H] = [1380, 880];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const PORT = await new Promise((resolve, reject) => {
  const server = createServer();
  server.once("error", reject);
  server.listen(0, "127.0.0.1", () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});

silence(dataDir);
const child = spawn(exe, [], {
  env: {
    ...process.env,
    YIMUSIC_DATA_DIR: dataDir,
    ...(legacyDir ? { YIMUSIC_LEGACY_DIR: legacyDir } : {}),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    YIMUSIC_MAIN_DEBUG_PORT: String(PORT)
  },
  stdio: ["ignore", "pipe", "pipe"]
});
let stderr = "";
child.stderr.on("data", (d) => (stderr += d));
child.stdout.on("data", (d) => (stderr += d));

let target;
for (let i = 0; i < 80 && !target; i++) {
  await sleep(500);
  try {
    target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((t) => t.type === "page");
  } catch {}
}
if (!target) {
  console.log("FAIL CDP não respondeu", stderr.slice(-800));
  child.kill();
  process.exit(1);
}
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const pending = new Map();
ws.onmessage = (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
};
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = ++id;
    pending.set(i, r);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
const evaluate = async (expr) => {
  const res = await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
  return res.result?.exceptionDetails ? `erro: ${res.result.exceptionDetails.exception?.description || res.result.exceptionDetails.text}` : res.result?.result?.value;
};

// ---- passos (mesmos seletores de compare.mjs) ----
const FREEZE = `(() => { if (document.getElementById("visual-freeze")) return "ok"; const s = document.createElement("style"); s.id = "visual-freeze";
  s.textContent = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}";
  document.head.appendChild(s); return "ok"; })()`;
// Antes de cada captura: termina/cancela animações da Web Animations API (o
// FREEZE só pega as de CSS) e tira o foco, que depende de a janela estar ativa.
const SETTLE = `(() => { for (const a of document.getAnimations()) { try { a.finish(); } catch { a.cancel(); } }
  document.activeElement?.blur?.(); return "ok"; })()`;
const click = (sel) => `(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return "sem " + ${JSON.stringify(sel)}; e.click(); return "ok"; })()`;
const nav = (title) => `(() => { const b = [...document.querySelectorAll(".nav-item")].find(x => x.title === ${JSON.stringify(title)}); if (!b) return "sem aba " + ${JSON.stringify(title)}; b.click(); return "ok"; })()`;
const closeModal = `(() => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); return "ok"; })()`;
const waitFor = (sel, ms = 10000) => `new Promise((ok) => { const t0 = Date.now(); const tick = () => {
  if (document.querySelector(${JSON.stringify(sel)})) return ok("ok");
  if (Date.now() - t0 > ${ms}) return ok("sem " + ${JSON.stringify(sel)});
  setTimeout(tick, 200); }; tick(); })`;
const typeSearch = (text) => `(() => { const i = document.querySelector(".desktop-search-box input"); if (!i) return "sem busca";
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(text)});
  i.dispatchEvent(new Event("input", { bubbles: true })); return "ok"; })()`;
const rightClick = (sel) => `(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return "sem " + ${JSON.stringify(sel)};
  const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); return "ok"; })()`;
const clickText = (sel, text) => `(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(text)}));
  if (!e) return "sem " + ${JSON.stringify(text)}; e.click(); return "ok"; })()`;
const toTop = `(() => { document.querySelector(".main-scroll-area")?.scrollTo(0, 0); return "ok"; })()`;
const shortcuts = `(() => { window.dispatchEvent(new KeyboardEvent("keydown", { key: "?", code: "Slash", shiftKey: true, bubbles: true })); return "ok"; })()`;
const lock = [
  `(async () => { const inv = (c, a) => window.__TAURI__.core.invoke(c, a);
    await inv("security_set_pin", { pin: "segredo1", currentPin: null }); await inv("security_lock"); return "ok"; })()`,
  waitFor(".lock-screen")
];
const unlock = [
  `(async () => { const inv = (c, a) => window.__TAURI__.core.invoke(c, a);
    await inv("security_unlock", { pin: "segredo1" }); await inv("security_remove_pin", { currentPin: "segredo1" }); return "ok"; })()`
];

const LOGIN_SCENES = [
  { name: "login", steps: [waitFor(".google-login-viewport")] },
  { name: "login-avancado", steps: [click(".lg-advanced-toggle"), waitFor(".lg-cookie-form")], after: [click(".lg-advanced-toggle")] },
  { name: "bloqueio", steps: lock, after: unlock }
];
const APP_SCENES = [
  { name: "inicio", steps: [nav("Início"), waitFor(".quick-pick-item"), toTop] },
  { name: "menu-recolhido", steps: [click(".sidebar-collapse-btn")], after: [click(".sidebar-collapse-btn")] },
  { name: "explorar", steps: [nav("Explorar"), waitFor(".top-track-row"), toTop] },
  { name: "busca", steps: [typeSearch("daft punk"), waitFor(".top-result-card"), toTop], after: [typeSearch("")] },
  { name: "biblioteca", steps: [nav("Biblioteca"), waitFor(".playlist-card"), toTop] },
  { name: "curtidas", steps: [nav("Músicas Curtidas"), waitFor(".top-track-row"), toTop] },
  { name: "historico", steps: [nav("Histórico"), toTop] },
  { name: "downloads", steps: [nav("Downloads Offline"), toTop] },
  { name: "playlist", steps: [click(".playlists-list .playlist-item"), waitFor(".top-track-row"), toTop] },
  { name: "menu-faixa", steps: [rightClick(".top-track-row"), waitFor(".track-menu")], after: [closeModal] },
  {
    name: "adicionar",
    steps: [rightClick(".top-track-row"), waitFor(".track-menu"), clickText(".track-menu button", "Adicionar à playlist"), waitFor(".atp-item")],
    after: [closeModal]
  },
  { name: "artista", steps: [click(".top-track-row .artist-link"), waitFor(".artist-hero"), toTop] },
  { name: "fila", steps: [nav("Início"), click('button[title="Fila de Reprodução"]'), waitFor(".queue-drawer")], after: [closeModal] },
  { name: "equalizador", steps: [click('button[title="Equalizador DSP"]'), waitFor(".eq-modal-card")], after: [closeModal] },
  { name: "letras", steps: [click('button[title="Letras Sincronizadas (Karaokê)"]'), waitFor(".lyrics-modal-backdrop")], after: [closeModal] },
  { name: "visualizador", steps: [click('button[title="Espectro Visualizador de Áudio"]'), waitFor(".visualizer-card")], after: [closeModal] },
  { name: "conta", steps: [click(".user-profile-avatar-btn"), waitFor(".am-name")], after: [closeModal] },
  { name: "atalhos", steps: [shortcuts, waitFor(".shortcuts-modal")], after: [closeModal] },
  { name: "configuracoes", steps: [nav("Configurações"), waitFor(".settings-view"), toTop] },
  {
    name: "config-seguranca",
    steps: [waitFor(".sp-panel"), `(() => { const p = document.querySelector(".sp-panel"); if (!p) return "sem .sp-panel"; p.scrollIntoView({ block: "center" }); return "ok"; })()`]
  },
  { name: "config-fim", steps: [`(() => { const a = document.querySelector(".main-scroll-area"); if (!a) return "sem scroll"; a.scrollTo(0, a.scrollHeight); return "ok"; })()`] },
  { name: "bloqueio", steps: [toTop, ...lock], after: unlock }
];

// ---- coleta de estilos ----
// Valores "neutros" são omitidos para encolher o JSON; o diff trata ausente como neutro.
const COLLECT = `(() => {
  const PROPS = ["color", "background-color", "background-image", "border-top", "border-right", "border-bottom", "border-left",
    "border-radius", "outline", "padding", "margin", "gap", "font-size", "font-weight", "font-family", "line-height",
    "letter-spacing", "text-transform", "box-shadow", "text-shadow", "z-index", "opacity", "filter", "backdrop-filter",
    "transform", "transition", "animation", "display", "position"];
  const NEUTRAL = new Set(["", "none", "normal", "auto", "0px", "rgba(0, 0, 0, 0)", "0px none rgb(0, 0, 0)", "all 0s ease 0s", "none 0s ease 0s 1 normal none running"]);
  const sig = (e) => e.tagName.toLowerCase() + [...e.classList].sort().map((c) => "." + c).join("");
  const out = {};
  const walk = (el, prefix) => {
    const counts = new Map();
    for (const c of el.children) {
      const s = sig(c);
      const n = (counts.get(s) || 0);
      counts.set(s, n + 1);
      const path = (prefix ? prefix + " > " : "") + s + (n ? "[" + n + "]" : "");
      const cs = getComputedStyle(c);
      if (cs.display === "none") continue;
      const r = c.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && !["script", "style", "link", "meta"].includes(c.tagName.toLowerCase())) {
        const p = { w: Math.round(r.width), h: Math.round(r.height) };
        for (const k of PROPS) { const v = cs.getPropertyValue(k); if (!NEUTRAL.has(v)) p[k] = v; }
        out[path] = p;
      }
      walk(c, path);
    }
  };
  walk(document.body, "");
  return out;
})()`;

const report = [];
const log = (l) => {
  report.push(l);
  if (!l.endsWith(": ok")) console.log(l);
};
async function capture(scene) {
  const dir = join(outDir, scene);
  mkdirSync(dir, { recursive: true });
  for (const t of THEMES) {
    await evaluate(`(() => { document.documentElement.dataset.theme = ${JSON.stringify(t)}; return "ok"; })()`);
    await sleep(350);
    await evaluate(SETTLE);
    const shot = await send("Page.captureScreenshot", { format: "png" });
    if (shot.result?.data) writeFileSync(join(dir, `${t}.png`), Buffer.from(shot.result.data, "base64"));
    const styles = await evaluate(COLLECT);
    writeFileSync(join(dir, `${t}.json`), JSON.stringify({ scene, theme: t, viewport: [W, H], elements: styles }));
    log(`${scene}/${t}: ${Object.keys(styles || {}).length} elementos`);
  }
}

await send("Runtime.enable");
await send("Page.enable");
let mode = "";
for (let i = 0; i < 120 && !mode; i++) {
  mode = await evaluate(`document.querySelector(".playerbar") ? "app" : document.querySelector(".google-login-viewport") ? "login" : ""`);
  if (!mode) await sleep(250);
}
// A tela de login aparece por um instante antes de a sessão salva carregar: confirma o modo.
if (mode === "login") {
  for (let i = 0; i < 40; i++) {
    await sleep(250);
    if (await evaluate(`!!document.querySelector(".playerbar")`)) {
      mode = "app";
      break;
    }
  }
}
if (!mode) {
  console.log("FAIL a UI não montou (sem .playerbar nem .google-login-viewport)", stderr.slice(-800));
  child.kill();
  process.exit(1);
}
await sleep(1500);
await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await evaluate(FREEZE);
const originalTheme = await evaluate(`document.documentElement.dataset.theme`);
log(`modo: ${mode} (tema salvo: ${originalTheme}); viewport ${W}x${H}`);

for (const scene of mode === "app" ? APP_SCENES : LOGIN_SCENES) {
  for (const step of scene.steps) log(`${scene.name}: ${await evaluate(step)}`);
  await sleep(900);
  await capture(scene.name);
  for (const step of scene.after || []) log(`${scene.name} (depois): ${await evaluate(step)}`);
  await sleep(400);
}

writeFileSync(join(outDir, "report.txt"), report.join("\n") + "\n");
ws.close();
child.kill();
await sleep(1500);
console.log(`snapshot gravado em ${outDir}`);
process.exit(0);
