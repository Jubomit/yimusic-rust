// M7 no app Rust: cartão Windows nas Configurações, "Iniciar com o Windows" (registro, valor do debug), fechar a janela
// (encerra o processo), notificação só fora de foco, instância única
// (a 2ª abertura mostra a 1ª e sai), iniciar minimizado, bandeja/miniatura/progresso alimentados e recusados bloqueado.
// Uso: node tests/e2e/m7-windows.mjs <exe-debug> <tmpBase> <legacyDir>
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, rmSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { silence } from "./audio.mjs";

const [exeArg, base, legacyDir] = process.argv.slice(2);
silence(base);
const exe = resolve(exeArg);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};
const ps = (cmd) => execFileSync("powershell", ["-NoProfile", "-Command", cmd + "; exit 0"], { encoding: "utf8" }).trim();
const mainPid = Number(ps(`(Get-Process yimusic -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Id)`)) || 0;
const mainRunning = mainPid > 0;
const canSingleInstance = !mainRunning;
const RUN = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const runValue = () => ps(`(Get-ItemProperty -Path '${RUN}' -Name 'YiMusic-rust-dev' -ErrorAction SilentlyContinue).'YiMusic-rust-dev'`);
const WINLIST = String.raw`Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class WL {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static List<string> List(uint want) {
    var r = new List<string>();
    EnumWindows((h, l) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid == want) {
      var t = new StringBuilder(256); GetWindowText(h, t, 256); var c = new StringBuilder(256); GetClassName(h, c, 256);
      if (t.Length > 0) r.Add(t + " | " + c + " | visivel=" + IsWindowVisible(h) + " min=" + IsIconic(h)); } return true; }, IntPtr.Zero);
    return r;
  }
}
'@
[WL]::List([uint32]$ProcId) | ForEach-Object { $_ }`;
const winState = (pid) =>
  execFileSync("powershell", ["-NoProfile", "-Command", "$ProcId = " + pid + "; " + WINLIST], { encoding: "utf8" })
    .split(String.fromCharCode(10))
    .find((l) => l.startsWith("YiMusic | Tauri Window")) || "sem-janela";

async function launch(dataDir, port, args = [], singleInstance = canSingleInstance) {
  const env = { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, ...(singleInstance ? { YIMUSIC_SINGLE_INSTANCE: "1" } : {}), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, YIMUSIC_MAIN_DEBUG_PORT: String(port) };
  const child = spawn(exe, args, { env, stdio: ["ignore", "pipe", "pipe"] });
  let childErr = "";
  child.stdout?.on("data", () => {});
  child.stderr?.on("data", (d) => { childErr += d.toString(); });
  let t;
  let last = "";
  for (let i = 0; i < 100 && !t; i++) {
    await sleep(300);
    if (child.exitCode !== null) break;
    try {
      const r = await fetch(`http://127.0.0.1:${port}/json`);
      const pages = await r.json();
      t = pages.find((x) => x.type === "page" && (x.url.includes("tauri") || x.url.includes("localhost:1420")));
      if (!t) last = JSON.stringify(pages).slice(0, 400);
    } catch (e) { last = e.message; }
  }
  if (!t) {
    const state = winState(child.pid);
    child.kill();
    throw new Error(`CDP indisponível na porta ${port}; pid=${child.pid}; janela=${state}; saída=${child.exitCode}; cdp=${last}; ${childErr.slice(0, 500)}`);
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
  const waitFor = async (e, ms = 20000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const v = await js(e); if (v) return v; await sleep(300); } return null; };
  const call = (c, a = {}) => js(`window.__TAURI__.core.invoke(${JSON.stringify(c)}, ${JSON.stringify(a)}).then(v => ({ ok: true, v }), e => ({ ok: false, e }))`);
  const sw = (label) => js(`(() => { const i = document.querySelector('input[aria-label="${label}"]'); if (!i) return null; i.click(); return true; })()`);
  const swState = (label) => js(`document.querySelector('input[aria-label="${label}"]')?.checked`);
  return { child, js, waitFor, call, sw, swState, errors, close: () => ws.close() };
}

const dir = join(base, "m7");
const PORT = 9500 + (process.pid % 400);
let app;
try {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  if (mainRunning) {
    console.log("INFO: YiMusic principal aberto; teste usa dados temporários e não aciona a instância única.");
  }
  ps(`Remove-ItemProperty -Path '${RUN}' -Name 'YiMusic-rust-dev' -ErrorAction SilentlyContinue`);
  app = await launch(dir, PORT);
  check("app aberto com a conta", !!(await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000)));
  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  check("cartão Windows nas Configurações", !!(await app.waitFor(`[...document.querySelectorAll(".st-card-title")].some(h => h.textContent.includes("Windows"))`)));
  check("Sobre mostra a versão", !!(await app.waitFor(`[...document.querySelectorAll(".st-row-text strong")].some(s => /^YiMusic Pro v2\\.1\\.0$/.test(s.textContent))`)));
  check("padrões: progresso ligado e notificação desligada", (await app.swState("Progresso na barra de tarefas")) === true && (await app.swState("Notificar faixas novas")) === false);

  await app.sw("Iniciar com o Windows");
  await sleep(800);
  const v1 = runValue();
  check("iniciar com o Windows grava o registro", v1.toLowerCase().includes("yimusic.exe") && !v1.includes("--start-minimized"), v1);
  check("iniciar minimizado habilitado", (await app.js(`document.querySelector('input[aria-label="Iniciar minimizado"]')?.disabled`)) === false);
  await app.sw("Iniciar minimizado");
  await sleep(800);
  check("iniciar minimizado grava o argumento", runValue().endsWith("--start-minimized"), runValue());
  await app.sw("Iniciar com o Windows");
  await sleep(800);
  check("desligar remove do registro", runValue() === "" && (await app.swState("Iniciar minimizado")) === false);

  const pb = await app.call("desktop_playback", { playing: true, hasTrack: true, title: "Faixa\u0007 teste", artist: "Artista", progress: 0.4 });
  check("estado da reprodução aceito (bandeja/miniatura/progresso)", pb.ok);
  const noPref = await app.call("desktop_notify_track", { title: "Teste", artist: "A" });
  check("notificação desligada por padrão", noPref.ok && noPref.v === false);
  await app.sw("Notificar faixas novas");
  await sleep(800);
  const prefs = JSON.parse(readFileSync(join(dir, "state.json"), "utf8")).desktop_prefs;
  check("preferências salvas", prefs?.desktopNotifications === true, JSON.stringify(prefs));
  if (!mainRunning) {
    const focused = await app.call("desktop_notify_track", { title: "Teste", artist: "A" });
    const hasFocus = await app.js(`document.hasFocus()`);
    check("notificação segue o foco da janela", focused.ok && focused.v === !hasFocus, `foco=${hasFocus}`);
  }

  await app.call("window_minimize");
  await sleep(1500);
  const hidden = await app.call("desktop_notify_track", { title: "YiMusic teste M7", artist: "Notificação de teste" });
  check("fora de foco: notifica", hidden.ok && hidden.v === true, JSON.stringify(hidden));

  if (canSingleInstance) {
    const second = spawn(exe, [], { env: { ...process.env, YIMUSIC_DATA_DIR: dir, YIMUSIC_SINGLE_INSTANCE: "1" }, stdio: "ignore" });
    const exited = await new Promise((r) => { second.on("exit", (c) => r(c)); setTimeout(() => r("viva"), 15000); });
    await sleep(1000);
    const vis2 = winState(app.child.pid);
    check("2ª instância sai e mostra a 1ª", exited !== "viva" && /min=False/.test(vis2), `saída=${exited} ${vis2}`);
  }

  await app.call("security_set_pin", { pin: "segredo1", currentPin: null });
  await app.call("security_lock");
  const lockedLogin = await app.call("desktop_set_login_item", { enabled: true, minimized: false });
  check("bloqueado: iniciar com o Windows recusado", !lockedLogin.ok && runValue() === "");
  const lockedNotify = await app.call("desktop_notify_track", { title: "Segredo", artist: "x" });
  check("bloqueado: sem notificação", lockedNotify.ok && lockedNotify.v === false);
  await app.call("security_unlock", { pin: "segredo1" });
  await app.call("security_remove_pin", { currentPin: "segredo1" });
  const bad = await app.js(`window.__TAURI__.core.invoke("desktop_playback", { playing: true }).then(() => "ok", () => "recusado")`);
  check("estado malformado recusado", bad === "recusado");
  const errs = app.errors.filter((e) => !/favicon/i.test(e));
  check("console limpo", errs.length === 0, errs.slice(0, 3).join(" | "));

  await app.call("window_close");
  for (let i = 0; i < 20 && app.child.exitCode === null; i++) await sleep(300);
  check("X encerra o processo", app.child.exitCode !== null, `código=${app.child.exitCode}`);
  app.close();
  await sleep(1000);

  app = await launch(dir, PORT + 1, ["--start-minimized"]);
  await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000);
  await sleep(1500);
  check("--start-minimized abre minimizado", /min=True/.test(winState(app.child.pid)), winState(app.child.pid));
  if (mainRunning) {
    const still = ps(`(Get-Process -Id ${mainPid} -ErrorAction SilentlyContinue).Id`) === String(mainPid);
    check("app principal continua aberto e intocado", still, `pid=${mainPid}`);
  }
  app.close();
  app.child.kill();
  await sleep(2000);
} catch (e) {
  check("execução", false, e.stack);
  app?.child.kill();
} finally {
  ps(`Remove-ItemProperty -Path '${RUN}' -Name 'YiMusic-rust-dev' -ErrorAction SilentlyContinue`);
  await sleep(1000);
  rmSync(dir, { recursive: true, force: true });
  const pass = results.filter((r) => r.startsWith("PASS")).length;
  console.log(`\n${pass}/${results.length} PASS`);
  process.exit(pass === results.length ? 0 : 1);
}
