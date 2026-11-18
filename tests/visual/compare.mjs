// Teste visual: mesmas telas no app Electron e no app Rust, mesma janela e mesma conta.
// Uso: node tests/visual/compare.mjs <react-dir> <rust-exe> <saida> [fase]
// Electron: cópia temporária do perfil de dev (react/scripts/dev-session.mjs). Rust: build debug com
// YIMUSIC_DATA_DIR temporário e a mesma sessão importada (YIMUSIC_LEGACY_DIR). Capturas têm dados da conta:
// a pasta de saída fica fora do repositório.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [reactDir, rustExe, outDir, phase = "M1"] = process.argv.slice(2);
mkdirSync(outDir, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const SIZES = [
  [1380, 880],
  [1024, 680]
];
const FREEZE = `(() => { const s = document.createElement("style"); s.id = "visual-freeze";
  s.textContent = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}";
  document.head.appendChild(s); return true; })()`;
const click = (sel) => `(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return "sem " + ${JSON.stringify(sel)}; e.click(); return "ok"; })()`;
const nav = (title) => `(() => { const b = [...document.querySelectorAll(".nav-item")].find(x => x.title === ${JSON.stringify(title)}); if (!b) return "sem aba"; b.click(); return "ok"; })()`;
const theme = (t) => `(() => { document.documentElement.dataset.theme = ${JSON.stringify(t)}; return ${JSON.stringify(t)}; })()`;
const closeModal = `(() => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); return "ok"; })()`;

const waitFor = (sel) => `new Promise((ok) => { const t0 = Date.now(); const tick = () => {
  if (document.querySelector(${JSON.stringify(sel)})) return ok("ok");
  if (Date.now() - t0 > 20000) return ok("sem " + ${JSON.stringify(sel)});
  setTimeout(tick, 200); }; tick(); })`;
const typeSearch = (text) => `(() => { const i = document.querySelector(".desktop-search-box input"); if (!i) return "sem busca";
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(text)});
  i.dispatchEvent(new Event("input", { bubbles: true })); return "ok"; })()`;
const rightClick = (sel) => `(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return "sem " + ${JSON.stringify(sel)};
  const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); return "ok"; })()`;
const clickText = (sel, text) => `(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(text)}));
  if (!e) return "sem " + ${JSON.stringify(text)}; e.click(); return "ok"; })()`;
const toTop = `(() => { document.querySelector(".main-scroll-area")?.scrollTo(0, 0); return "ok"; })()`;

const SCENES = {
  M3: [
    { name: "inicio", steps: [theme("dark"), nav("Início"), waitFor(".quick-pick-item"), toTop] },
    { name: "explorar", steps: [nav("Explorar"), waitFor(".top-track-row"), toTop] },
    { name: "busca", steps: [typeSearch("daft punk"), waitFor(".top-result-card"), toTop], after: [typeSearch("")] },
    { name: "biblioteca", steps: [nav("Biblioteca"), waitFor(".playlist-card"), toTop] },
    { name: "curtidas", steps: [nav("Músicas Curtidas"), waitFor(".top-track-row"), toTop] },
    { name: "historico", steps: [nav("Histórico"), toTop] },
    { name: "playlist", steps: [click(".playlists-list .playlist-item"), waitFor(".top-track-row"), toTop] },
    { name: "menu-faixa", steps: [rightClick(".top-track-row"), waitFor(".track-menu")], after: [closeModal] },
    { name: "adicionar", steps: [rightClick(".top-track-row"), waitFor(".track-menu"), clickText(".track-menu button", "Adicionar à playlist"), waitFor(".atp-item")], after: [closeModal] },
    { name: "artista", steps: [click(".top-track-row .artist-link"), waitFor(".artist-hero"), waitFor(".top-track-row"), toTop] }
  ],
  M4: [
    {
      name: "tocando",
      steps: [
        theme("dark"),
        typeSearch("daft punk get lucky"),
        waitFor(".search-view .top-tracks-table .top-track-row"),
        `(() => { const r = [...document.querySelectorAll(".search-view .top-tracks-table .top-track-row")].find(r => /Daft Punk/.test(r.querySelector(".track-row-artist")?.textContent) && /^Get Lucky/.test(r.querySelector(".track-row-title-text")?.textContent)); if (!r) return "sem faixa"; r.click(); return "ok"; })()`,
        `new Promise((ok) => setTimeout(() => ok("ok"), 9000))`,
        click(".main-play-btn"),
        typeSearch(""),
        nav("Início"),
        toTop
      ]
    },
    { name: "fila", steps: [click('button[title="Fila de Reprodução"]'), waitFor(".queue-item")], after: [closeModal] },
    { name: "equalizador", steps: [click('button[title="Equalizador DSP"]'), waitFor(".eq-modal-card")], after: [closeModal] },
    { name: "letras", steps: [click('button[title="Letras Sincronizadas (Karaokê)"]'), waitFor(".lyrics-line")], after: [closeModal] },
    { name: "tocando-agora", steps: [click(".thumb-expand-btn"), waitFor(".np-line")], after: [closeModal] },
    { name: "visualizador", steps: [click('button[title="Espectro Visualizador de Áudio"]'), waitFor(".visualizer-canvas")], after: [closeModal] },
    { name: "configuracoes", steps: [nav("Configurações"), toTop] }
  ],
  M5: [
    { name: "conta", steps: [theme("dark"), nav("Início"), click(".user-profile-avatar-btn"), waitFor(".am-name")], after: [closeModal] },
    { name: "seguranca", steps: [nav("Configurações"), waitFor(".sp-panel"), `(() => { document.querySelector(".sp-panel").scrollIntoView({ block: "center" }); return "ok"; })()`] },
    {
      name: "bloqueio",
      steps: [
        `(async () => { const s = window.electronAPI?.security; const inv = (c, a) => window.__TAURI__.core.invoke(c, a);
          await (s ? s.setPin("segredo1", null) : inv("security_set_pin", { pin: "segredo1", currentPin: null }));
          await (s ? s.lock() : inv("security_lock")); return "ok"; })()`,
        waitFor(".lock-screen")
      ],
      after: [
        `(async () => { const s = window.electronAPI?.security; const inv = (c, a) => window.__TAURI__.core.invoke(c, a);
          await (s ? s.unlock("segredo1") : inv("security_unlock", { pin: "segredo1" }));
          await (s ? s.removePin("segredo1") : inv("security_remove_pin", { currentPin: "segredo1" })); return "ok"; })()`
      ]
    }
  ],
  M6: [
    { name: "downloads", steps: [theme("dark"), nav("Downloads Offline"), waitFor(".downloads-view .empty-state-box"), toTop] },
    {
      name: "downloads-auto",
      steps: [click(".downloads-auto-toggle"), waitFor(".downloads-auto-toggle.active")],
      after: [click(".downloads-auto-toggle")]
    },
    {
      name: "config-downloads",
      steps: [
        nav("Configurações"),
        waitFor('select[aria-label="Limite de espaço dos downloads em GB"]'),
        `(() => { document.querySelector('select[aria-label="Limite de espaço dos downloads em GB"]').closest("section").scrollIntoView({ block: "center" }); return "ok"; })()`
      ]
    },
    { name: "curtidas-baixar", steps: [nav("Músicas Curtidas"), waitFor(".top-track-row"), toTop] },
    { name: "menu-baixar", steps: [rightClick(".top-track-row"), waitFor(".track-menu")], after: [closeModal] }
  ],
  M8: [
    { name: "config-topo", steps: [theme("dark"), nav("Configurações"), waitFor(".settings-view"), toTop] },
    {
      name: "config-windows",
      steps: [
        `(() => { const h = [...document.querySelectorAll(".st-card-title")].find(x => x.textContent.includes("Windows")); if (!h) return "sem Windows"; h.closest("section").scrollIntoView({ block: "start" }); return "ok"; })()`
      ]
    },
    { name: "config-sobre", steps: [`(() => { const a = document.querySelector(".main-scroll-area"); a.scrollTo(0, a.scrollHeight); return "ok"; })()`] },
    { name: "atalhos", steps: [toTop, `(() => { window.dispatchEvent(new KeyboardEvent("keydown", { key: "?", code: "Slash", shiftKey: true, bubbles: true })); return "ok"; })()`], after: [closeModal] }
  ],
  M1: [
    { name: "inicio", steps: [theme("dark"), nav("Início")] },
    { name: "menu-recolhido", steps: [click(".sidebar-collapse-btn")], after: [click(".sidebar-collapse-btn")] },
    { name: "atalhos", steps: [`(() => { window.dispatchEvent(new KeyboardEvent("keydown", { key: "?", code: "Slash", shiftKey: true, bubbles: true })); return "ok"; })()`], after: [closeModal] },
    { name: "tema-light", steps: [theme("light")] },
    { name: "tema-oled", steps: [theme("oled")] },
    { name: "tema-sunset", steps: [theme("sunset")] },
    { name: "tema-dark", steps: [theme("dark")] }
  ]
};

async function rustApp() {
  const data = mkdtempSync(join(tmpdir(), "yimusic-visual-rs-"));
  const port = 9341;
  const child = spawn(rustExe, [], {
    env: {
      ...process.env,
      YIMUSIC_DATA_DIR: data,
      YIMUSIC_LEGACY_DIR: process.env.YIMUSIC_SESSION_SOURCE || join(process.env.APPDATA, "yimusic-dev"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`
    },
    stdio: "ignore"
  });
  let t;
  for (let i = 0; i < 80 && !t; i++) {
    await sleep(500);
    try {
      t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page");
    } catch {}
  }
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const pending = new Map();
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (pending.has(d.id)) {
      pending.get(d.id)(d);
      pending.delete(d.id);
    }
  };
  const send = (method, params = {}) =>
    new Promise((r) => {
      const i = ++id;
      pending.set(i, r);
      ws.send(JSON.stringify({ id: i, method, params }));
    });
  return {
    name: "rust",
    evaluate: async (js) => (await send("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true })).result?.result?.value,
    resize: (w, h) => send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false }),
    shot: async (file) => writeFileSync(file, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")),
    close: async () => {
      child.kill();
      await sleep(1500);
      rmSync(data, { recursive: true, force: true });
    }
  };
}

async function electronApp() {
  const { launchLoggedIn } = await import(pathToFileURL(join(reactDir, "scripts", "dev-session.mjs")).href);
  const s = await launchLoggedIn();
  return {
    name: "electron",
    evaluate: (js) => s.page.evaluate(js),
    resize: (w, h) => s.page.setViewportSize({ width: w, height: h }),
    shot: (file) => s.page.screenshot({ path: file }),
    close: () => s.close()
  };
}

async function waitReady(app) {
  for (let i = 0; i < 60; i++) {
    if (await app.evaluate(`!!document.querySelector(".playerbar")`)) return true;
    await sleep(500);
  }
  return false;
}

const report = [];
for (const make of [electronApp, rustApp]) {
  const app = await make();
  const ready = await waitReady(app);
  report.push(`${app.name}: pronto=${ready}`);
  await app.evaluate(FREEZE);
  for (const [w, h] of SIZES) {
    await app.resize(w, h);
    for (const scene of SCENES[phase]) {
      for (const step of scene.steps) report.push(`${app.name} ${scene.name}: ${await app.evaluate(step)}`);
      await sleep(900);
      await app.shot(join(outDir, `${scene.name}-${w}x${h}-${app.name}.png`));
      for (const step of scene.after || []) await app.evaluate(step);
      await sleep(300);
    }
  }
  await app.close();
}
writeFileSync(join(outDir, "report.txt"), report.join("\n"));
console.log(report.filter((l) => !l.endsWith(": ok") && !/: (dark|light|oled|sunset)$/.test(l)).join("\n") || "passos ok");
