// M5 no app Rust: conta salva abre na hora, janela da conta, PIN (definir, bloquear, 5 erros sem espera e o 6º com
// espera, desbloquear), comandos de dados recusados bloqueado, sair da conta (sem revogar no Google: a sessão é
// a do app atual), tela de login, código de TV (pede o código e cancela) e purga com preferências ilegíveis.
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

const PIN = "segredo1";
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

  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  await app.waitFor(`!!document.querySelector(".sp-panel")`);
  await app.clickText(".sp-actions .am-btn", "Definir PIN");
  await app.waitFor(`document.querySelectorAll(".sp-form input[type=password]").length === 2`);
  await app.js(`(() => { const [a, b] = document.querySelectorAll(".sp-form input[type=password]"); for (const [i, v] of [[a, ${JSON.stringify(PIN)}], [b, "diferente"]]) { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, v); i.dispatchEvent(new Event("input", { bubbles: true })); } })()`);
  await app.js(`document.querySelector(".sp-form").requestSubmit()`);
  check("PINs diferentes recusados", !!(await app.waitFor(`document.querySelector(".sp-error")?.textContent === "Os PINs não coincidem."`)));
  await app.js(`(() => { const [, b] = document.querySelectorAll(".sp-form input[type=password]"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(b, ${JSON.stringify(PIN)}); b.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await app.js(`document.querySelector(".sp-form").requestSubmit()`);
  check("PIN salvo", !!(await app.waitFor(`[...document.querySelectorAll(".app-toast span")].some(s => s.textContent === "PIN salvo")`, 15000)));
  check("arquivo de segurança selado", existsSync(join(dirA, "security.rs.enc")) && !readFileSync(join(dirA, "security.rs.enc")).toString("latin1").includes(PIN));

  await app.clickText(".sp-actions .am-btn", "Bloquear agora");
  await sleep(1000);
  if (app.errors.length) console.log("ERROS após bloquear:", app.errors.join(" || "));
  check("bloquear: tela de PIN e app inerte", !!(await app.waitFor(`!!document.querySelector(".lock-screen") && document.querySelector(".app-container")?.hasAttribute("inert")`)));
  const blocked = await app.call("ytm_search", { query: "teste" });
  check("bloqueado: dados recusados", !blocked.ok && blocked.e.code === "locked", JSON.stringify(blocked.e));
  const acc = await app.call("auth_get_account");
  check("bloqueado: conta responde só 'app-locked'", acc.ok && acc.v.reason === "app-locked" && !acc.v.account);
  const pause = await app.call("player_cmd", { kind: "pause" });
  check("bloqueado: pausar continua liberado", pause.ok);

  const tryPin = async (p) => {
    await app.setValue("#lock-pin", p);
    await app.js(`document.querySelector(".lock-card").requestSubmit()`);
    await app.waitFor(`!document.querySelector(".lock-btn")?.textContent.includes("Verificando")`, 10000);
    await sleep(300);
    return app.js(`document.querySelector("#lock-error span")?.textContent || ""`);
  };
  let msgs = [];
  for (let i = 0; i < 4; i++) msgs.push(await tryPin("errado00"));
  check("4 erros sem espera", msgs.every((m) => m === "PIN incorreto."), msgs.join(" | "));
  const fifth = await tryPin("errado00");
  check("5º erro: espera de 1 s", /Aguarde 1 s/.test(fifth), fifth);
  await sleep(1300);
  const sixth = await tryPin("errado00");
  check("6º erro: espera de 2 s", /Aguarde 2 s/.test(sixth), sixth);
  await sleep(2300);
  await tryPin(PIN);
  check("PIN certo desbloqueia", !!(await app.waitFor(`!document.querySelector(".lock-screen") && !document.querySelector(".app-container")?.hasAttribute("inert")`, 10000)));
  await app.kill();

  app = await launch(dirA, 9373);
  await app.waitFor(`!!document.querySelector(".playerbar")`, 30000);
  await app.js(`[...document.querySelectorAll(".nav-item")].find(x => x.title === "Configurações").click()`);
  await app.waitFor(`!!document.querySelector(".sp-panel select")`);
  await app.js(`(() => { const s = document.querySelector(".sp-panel select"); s.value = "1"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await sleep(1500);
  const st = await app.call("security_get_state");
  check("bloqueio automático 1 min ligado", st.ok && st.v.autoLockMinutes === 1);
  await app.js(`(() => { const s = document.querySelector(".sp-panel select"); s.value = "0"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  check("desligar pede o PIN", !!(await app.waitFor(`document.querySelector(".sp-hint")?.textContent.includes("desligar")`)));
  await app.clickText(".sp-actions .am-btn", "Cancelar");
  await app.kill();
  app = await launch(dirA, 9374);
  check("PIN + bloqueio automático: abre bloqueado", !!(await app.waitFor(`!!document.querySelector(".lock-screen")`, 15000)));
  await app.setValue("#lock-pin", PIN);
  await app.js(`document.querySelector(".lock-card").requestSubmit()`);
  check("desbloquear e a conta é conferida", !!(await app.waitFor(`!document.querySelector(".lock-screen") && !!document.querySelector(".user-profile-avatar-btn")`, 30000)));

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

  const dirC = join(base, "c");
  rmSync(dirC, { recursive: true, force: true });
  mkdirSync(dirC, { recursive: true });
  writeFileSync(join(dirC, "security.rs.enc"), "YMS1lixo");
  writeFileSync(join(dirC, "state.json"), JSON.stringify({ theme: "dark", history: [] }));
  app = await launch(dirC, 9376, { legacy: false });
  check("ilegível: abre bloqueado com tentar de novo e purga", !!(await app.waitFor(`document.querySelector(".lock-card h2")?.textContent === "Não foi possível verificar o PIN"`, 15000)));
  await app.clickText(".lock-btn", "Purga de pânico");
  await app.waitFor(`[...document.querySelectorAll(".lock-btn")].some((b) => b.textContent.includes("Apagar tudo"))`);
  await app.clickText(".lock-btn", "Apagar tudo");
  check("purga: recomeça na tela de login", !!(await app.waitFor(`!!document.querySelector("#btn-google-login-native") && !document.querySelector(".lock-screen")`, 20000)));
  check("purga: preferências e dados apagados", !existsSync(join(dirC, "security.rs.enc")) && (!existsSync(join(dirC, "state.json")) || readFileSync(join(dirC, "state.json"), "utf8").trim() === "{}"));
  await app.kill();
} catch (err) {
  check("roteiro sem exceção", false, String(err));
}
console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
process.exit(0);
