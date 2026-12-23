// M5 no app Rust: conta salva abre na hora, janela da conta, sair da conta (sem revogar no Google: a sessão é
// a do app antigo), tela de login e cookie falso recusado.
// Uso: node tests/e2e/m5-security.mjs <exe-debug> <tmpBase> <legacyDir>
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync, existsSync, readFileSync } from "node:fs";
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

async function launch(dataDir, port, { legacy = true } = {}) {
  const env = { ...process.env, YIMUSIC_DATA_DIR: dataDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, YIMUSIC_MAIN_DEBUG_PORT: String(port), YIMUSIC_TEST_NO_REVOKE: "1" };
  if (legacy) env.YIMUSIC_LEGACY_DIR = legacyDir;
  else delete env.YIMUSIC_LEGACY_DIR;
  const child = spawn(exe, [], { env, stdio: "ignore" });
  let t;
  for (let i = 0; i < 100 && !t; i++) {
    await sleep(300);
    try {
      t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page" && x.url.includes("tauri"));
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
      await sleep(250);
    }
    return null;
  };
  const call = (cmd, args = {}) => js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => ({ ok: true, v }), e => ({ ok: false, e }))`);
  const setValue = (sel, v) => js(`(() => { const i = document.querySelector(${JSON.stringify(sel)}); if (!i) return false; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(v)}); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  const click = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
  const clickText = (sel, tx) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(tx)})); if (!e) return false; e.click(); return true; })()`);
  return { child, js, waitFor, call, setValue, click, clickText, errors, kill: async () => { child.kill(); await sleep(1500); } };
}

try {
  const dirA = join(base, "a");
  rmSync(dirA, { recursive: true, force: true });
  mkdirSync(dirA, { recursive: true });
  let app = await launch(dirA, 9371);
  check("conta confirmada e app aberto", !!(await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000)));
  await sleep(1500);
  const stored = JSON.parse(readFileSync(join(dirA, "state.json"), "utf8")).account || {};
  check("conta mínima salva (sem cookie)", stored.isConnected === true && !!stored.name && !JSON.stringify(stored).includes("SAPISID"), Object.keys(stored).join(","));
  await app.click(".user-profile-avatar-btn");
  check("janela da conta: nome, Premium e contadores", !!(await app.waitFor(`document.querySelector(".am-name")?.textContent && document.querySelector(".am-premium") && Number(document.querySelector(".am-stat-value")?.textContent) > 0`, 30000)), await app.js(`[...document.querySelectorAll(".am-stat-value")].map(e => e.textContent).join(" / ")`));
  await app.js(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))`);
  await app.kill();

  app = await launch(dirA, 9372);
  const fast = await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn") && !document.querySelector(".google-login-viewport")`, 4000);
  check("reabrir: app abre direto com a conta salva", !!fast);

  await app.call("store_set", { key: "theme", value: "light" });
  await app.click(".user-profile-avatar-btn");
  await app.waitFor(`!!document.querySelector(".am-foot")`);
  await app.clickText(".am-link", "Desconectar");
  check("sair: volta para a tela de login", !!(await app.waitFor(`!!document.querySelector(".google-login-viewport")`, 15000)));
  await sleep(1200);
  const after = JSON.parse(readFileSync(join(dirA, "state.json"), "utf8"));
  check("sair: cofre e dados da conta apagados, preferências mantidas", !existsSync(join(dirA, "vault.rs.enc")) && !after.account && !after.history && !after.liked && after.theme === "light", Object.keys(after).join(","));
  check("console sem erro", app.errors.length === 0, app.errors.slice(0, 2).join(" | "));
  await app.kill();

  const dirB = join(base, "b");
  rmSync(dirB, { recursive: true, force: true });
  mkdirSync(dirB, { recursive: true });
  app = await launch(dirB, 9375, { legacy: false });
  check("sem sessão: tela de login", !!(await app.waitFor(`!!document.querySelector("#btn-google-login-native")`, 20000)));
  check("sem sessão: dados pessoais recusados", !(await app.call("ytm_library")).ok);
  check("login por código removido", !(await app.js(`!!document.querySelector("#btn-google-login-device")`)));
  await app.clickText(".lg-advanced-toggle", "Opções avançadas");
  await app.waitFor(`!!document.querySelector("#lg-cookie-input")`);
  await app.js(`(() => { const t = document.querySelector("#lg-cookie-input"); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(t, "SAPISID=falso; SID=falso"); t.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await app.js(`document.querySelector(".lg-cookie-form").requestSubmit()`);
  const cookieErr = await app.waitFor(`document.querySelector(".lg-alert.error span")?.textContent || null`, 20000);
  check("cookie falso recusado sem trocar nada", !!cookieErr && !existsSync(join(dirB, "vault.rs.enc")), cookieErr);
  await app.kill();

} catch (err) {
  check("roteiro sem exceção", false, String(err));
}
console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
process.exit(0);
