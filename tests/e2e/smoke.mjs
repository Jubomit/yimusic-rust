// Smoke do M0 via CDP do WebView2. Uso: node tests/e2e/smoke.mjs <exe> <dataDir> <legacyDir>
// Desde o M5 sem sessão o app abre na tela de login: a sessão vem da pasta legada (só leitura)
import { spawn } from "node:child_process";
import { readFileSync, existsSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { silence } from "./audio.mjs";

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = await new Promise((resolve, reject) => {
  const server = createServer();
  server.once("error", reject);
  server.listen(0, "127.0.0.1", () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);

silence(dataDir);
const child = spawn(exe, [], {
  env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, ...(legacyDir ? { YIMUSIC_LEGACY_DIR: legacyDir } : {}), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT) },
  stdio: ["ignore", "pipe", "pipe"]
});
let stderr = "";
child.stderr.on("data", (d) => (stderr += d));
child.stdout.on("data", (d) => (stderr += d));

let target;
for (let i = 0; i < 60 && !target; i++) {
  await sleep(500);
  try {
    const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
    target = list.find((t) => t.type === "page");
  } catch {}
}
if (!target) {
  console.log("FAIL CDP não respondeu", stderr.slice(-500));
  child.kill();
  process.exit(1);
}

const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const pending = new Map();
const consoleErrors = [];
ws.onmessage = (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
    consoleErrors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
  } else if (msg.method === "Runtime.exceptionThrown") {
    consoleErrors.push(msg.params.exceptionDetails.exception?.description || msg.params.exceptionDetails.text);
  } else if (msg.method === "Log.entryAdded" && msg.params.entry.level === "error") {
    consoleErrors.push(msg.params.entry.text);
  }
};
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = ++id;
    pending.set(i, r);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
const evaluate = async (expr) => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;

await send("Runtime.enable");
await send("Log.enable");
const uiReady = async () => {
  for (let i = 0; i < 80; i++) {
    if (await evaluate(`!!document.querySelector(".playerbar")`)) return true;
    await sleep(250);
  }
  return false;
};
await uiReady();
await send("Page.enable");
await send("Page.reload");
await sleep(500);
await uiReady();
await sleep(1500);

check("UI montou (TitleBar, Sidebar, PlayerBar)", (await evaluate(`!!(document.querySelector(".titlebar") && document.querySelector(".sidebar") && document.querySelector(".playerbar"))`)) === true);
check("lang pt-BR", (await evaluate(`document.documentElement.lang`)) === "pt-BR");
check("título", (await evaluate(`document.title`)) === "YiMusic", await evaluate(`document.title`));
check("fonte carregada", await evaluate(`document.fonts.check('16px "Plus Jakarta Sans"')`));
check("versão vinda do backend", (await evaluate(`window.__TAURI__.core.invoke("app_get_version")`)) === "2.2.0");
check("tema inicial", (await evaluate(`document.documentElement.dataset.theme`)) === "auto");

await evaluate(`[...document.querySelectorAll(".nav-item")].find(b => b.title === "Configurações").click()`);
await sleep(800);
await evaluate(`document.querySelector('[aria-label="Tema OLED (preto puro)"]').click()`);
await sleep(1500);
check("tema aplicado", (await evaluate(`document.documentElement.dataset.theme`)) === "oled");
const statePath = join(dataDir, "state.json");
const saved = existsSync(statePath) ? JSON.parse(readFileSync(statePath, "utf8")) : null;
check("state.json gravado", saved?.theme === "oled", JSON.stringify(saved));

const bad = await evaluate(`window.__TAURI__.core.invoke("store_set", { key: "theme", value: "neon" }).then(() => "aceitou", e => JSON.stringify(e))`);
check("store_set recusa tema inválido", bad.includes("invalid"), bad);
const badKey = await evaluate(`window.__TAURI__.core.invoke("store_set", { key: "ytm_x", value: {} }).then(() => "aceitou", e => JSON.stringify(e))`);
check("store_set recusa chave desconhecida", badKey.includes("invalid"), badKey);
const core = await evaluate(`window.__TAURI__.core.invoke("plugin:window|set_title", { label: "main", value: "x" }).then(() => "aceitou", e => String(e))`);
check("API de janela não liberada é negada", core !== "aceitou", core);

await evaluate(`document.querySelector(".win-maximize").click()`);
await sleep(1200);
check("maximizar + evento window:maximized", (await evaluate(`document.querySelector(".win-maximize").title`)) === "Restaurar");
await evaluate(`document.querySelector(".win-maximize").click()`);
await sleep(1200);
check("restaurar", (await evaluate(`document.querySelector(".win-maximize").title`)) === "Maximizar");
for (const [w, h] of [[1380, 880], [1024, 680]]) {
  await send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
  await sleep(600);
  const sw = await evaluate(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
  check(`sem rolagem horizontal em ${w}x${h}`, sw <= 0, `excesso=${sw}px`);
}
await send("Emulation.clearDeviceMetricsOverride");
await evaluate(`[...document.querySelectorAll(".nav-item")].find(b => b.title === "Início").click()`);
await sleep(800);
check("chips de humor só na Início", (await evaluate(`document.querySelectorAll(".mood-chip").length`)) === 6);

check("sem erros no console", consoleErrors.length === 0, consoleErrors.join(" | "));
await evaluate(`document.querySelector(".win-close").click()`);
await sleep(800);
// Desde o 2.1.0 o X pergunta (bandeja, fechar ou cancelar) com a bandeja ativa.
await evaluate(`[...document.querySelectorAll("#close-confirm-dialog button")].find(b => b.textContent.trim().startsWith("Fechar o YiMusic"))?.click()`);
await sleep(2000);
check("fechar encerra o processo", child.exitCode !== null, `exitCode=${child.exitCode}`);
if (child.exitCode === null) child.kill();

console.log(results.join("\n"));
if (stderr.trim()) console.log("--- stderr ---\n" + stderr.slice(-800));
