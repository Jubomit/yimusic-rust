// M8 no app Rust: navegação só com teclado (Tab/Enter/Esc, foco visível), movimento reduzido, avisos acessíveis
// (aria-live), preferências e tema persistindo ao reabrir, log de erros com segredos redigidos e console limpo.
// Uso: node tests/e2e/m8-polish.mjs <exe-debug> <tmpBase> <legacyDir>
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { silence } from "./audio.mjs";

const [exe, base, legacyDir] = process.argv.slice(2);
silence(base);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

async function launch(dataDir, port) {
  const env = { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, YIMUSIC_TEST_NO_REVOKE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, YIMUSIC_MAIN_DEBUG_PORT: String(port) };
  const child = spawn(exe, [], { env, stdio: "ignore" });
  let t;
  for (let i = 0; i < 100 && !t; i++) {
    await sleep(300);
    try { t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page" && x.url.includes("tauri")); } catch {}
  }
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const P = new Map();
  const errors = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (P.has(d.id)) { P.get(d.id)(d); P.delete(d.id); }
    else if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails?.exception?.description || "exceção");
    else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") errors.push(d.params.args.map((a) => a.value ?? a.description).join(" "));
  };
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  await send("Runtime.enable");
  const js = async (e) => (await send("Runtime.evaluate", { expression: e, awaitPromise: true, returnByValue: true })).result?.result?.value;
  const waitFor = async (e, ms = 20000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const v = await js(e); if (v) return v; await sleep(250); } return null; };
  const call = (c, a = {}) => js(`window.__TAURI__.core.invoke(${JSON.stringify(c)}, ${JSON.stringify(a)}).then(v => ({ ok: true, v }), e => ({ ok: false, e }))`);
  const key = async (k, code, keyCode, mods = 0) => {
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: k, code, windowsVirtualKeyCode: keyCode, modifiers: mods, ...(k === "Enter" ? { text: String.fromCharCode(13) } : {}) });
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: keyCode, modifiers: mods });
    await sleep(120);
  };
  return { child, send, js, waitFor, call, key, errors, close: () => ws.close() };
}

const dir = join(base, "m8");
let app;
try {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  app = await launch(dir, 9411);
  check("app aberto com a conta", !!(await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000)));
  await app.send("Page.bringToFront");
  await app.js(`document.activeElement?.blur(); document.body.focus(); true`);

  let reached = false;
  for (let i = 0; i < 40 && !reached; i++) {
    await app.key("Tab", "Tab", 9);
    reached = await app.js(`document.activeElement?.classList.contains("nav-item") && document.activeElement.title === "Explorar"`);
  }
  check("Tab chega à barra lateral", reached);
  const ring = await app.js(`(() => { const s = getComputedStyle(document.activeElement); return s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0 || s.boxShadow !== "none"; })()`);
  check("foco visível no item focado", !!ring, await app.js(`getComputedStyle(document.activeElement).outline`));
  await app.key("Enter", "Enter", 13);
  check("Enter abre Explorar", !!(await app.waitFor(`document.querySelector(".nav-item.active")?.title === "Explorar"`, 5000)));

  await app.js(`document.activeElement?.blur(); true`);
  await app.key("?", "Slash", 191, 8);
  check("? abre os atalhos de teclado", !!(await app.waitFor(`!!document.querySelector(".shortcuts-modal, [role=dialog]")`, 4000)));
  const trapped = await app.js(`!!document.activeElement?.closest("[role=dialog]")`);
  check("foco preso dentro do diálogo", trapped);
  await app.key("Escape", "Escape", 27);
  check("Esc fecha o diálogo", !!(await app.waitFor(`!document.querySelector("[role=dialog]")`, 4000)));

  const labels = await app.js(`[...document.querySelectorAll("button")].filter(b => b.offsetParent && !b.textContent.trim() && !b.getAttribute("aria-label") && !b.getAttribute("title")).map(b => b.className).slice(0, 5)`);
  check("botões só com ícone têm rótulo (aria-label/title)", labels.length === 0, labels.join(", "));
  const live = await app.js(`!!document.querySelector("[aria-live]")`);
  check("região aria-live para avisos", live);
  await app.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Biblioteca").click()`);
  await sleep(300);
  const anim = await app.js(`(() => { const e = document.querySelector(".animate-fade-in"); if (!e) return "sem elemento"; const s = getComputedStyle(e); return parseFloat(s.animationDuration) * 1000 + "ms"; })()`);
  check("movimento reduzido: animações praticamente zeradas", /^0(\.0\d*)?ms$|^0\.0[0-9]*ms$|^[0-9](\.\d+)?e-\d+ms$/.test(anim) || parseFloat(anim) <= 10, anim);
  await app.send("Emulation.setEmulatedMedia", { features: [] });

  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  await app.waitFor(`!!document.querySelector(".settings-view")`);
  await app.js(`(() => { const b = [...document.querySelectorAll(".theme-toggle button, .st-row button")].find(x => /claro/i.test(x.textContent + (x.title || "") + (x.getAttribute("aria-label") || ""))); if (b) b.click(); return !!b; })()`);
  await app.js(`document.querySelector('input[aria-label="Normalizar volume"]').click(); document.querySelector('input[aria-label="Progresso na barra de tarefas"]').click(); true`);
  await sleep(1500);
  const theme1 = await app.js(`document.documentElement.dataset.theme`);

  const logged = await app.call("app_log_error", { kind: "Teste", message: "falhou com SAPISID=segredo123 em https://x.googlevideo.com/videoplayback?sig=abc", stack: "Bearer abcdefghijklmnop" });
  const logFile = join(dir, "logs", "dev-errors.log");
  const logText = existsSync(logFile) ? readFileSync(logFile, "utf8") : "";
  check("log de erros gravado e redigido", logged.ok && logText.includes("[FRONTEND] [Teste]") && !/segredo123|sig=abc|abcdefghijklmnop/.test(logText), logText.split("\n")[1]);
  const errs = app.errors.filter((e) => !/favicon/i.test(e));
  check("console limpo", errs.length === 0, errs.slice(0, 3).join(" | "));
  app.close();
  app.child.kill();
  await sleep(2000);

  app = await launch(dir, 9412);
  await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000);
  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  await app.waitFor(`!!document.querySelector(".settings-view")`);
  const persisted = await app.js(`({ theme: document.documentElement.dataset.theme, normalize: document.querySelector('input[aria-label="Normalizar volume"]').checked, progress: document.querySelector('input[aria-label="Progresso na barra de tarefas"]').checked })`);
  check("tema e preferências persistem ao reabrir", persisted.theme === theme1 && persisted.normalize === false && persisted.progress === false, JSON.stringify({ ...persisted, theme1 }));

  await app.call("auth_panic_purge");
  await sleep(1500);
  check("pânico apaga os logs", !existsSync(join(dir, "logs")));
  app.close();
  app.child.kill();
  await sleep(2000);
} catch (e) {
  check("execução", false, e.stack);
  app?.child.kill();
} finally {
  await sleep(500);
  rmSync(dir, { recursive: true, force: true });
  const pass = results.filter((r) => r.startsWith("PASS")).length;
  console.log(`\n${pass}/${results.length} PASS`);
  process.exit(pass === results.length ? 0 : 1);
}
