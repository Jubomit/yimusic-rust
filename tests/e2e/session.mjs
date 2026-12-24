import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { launch, sleep } from "./harness.mjs";

const [exe, shots] = process.argv.slice(2);
const [A, B, C] = ["dQw4w9WgXcQ", "9bZkp7q19f0", "kJQP7kiw5Fk"];
const MARK = "YIMTESTE";
const port = await new Promise((resolve) => {
  const s = createServer().listen(0, "127.0.0.1", () => {
    const { port } = s.address();
    s.close(() => resolve(port));
  });
});
const seal = (file) =>
  execFileSync("powershell", [
    "-NoProfile",
    "-Command",
    `Add-Type -AssemblyName System.Security; $p = [Text.Encoding]::UTF8.GetBytes('SAPISID=falso; SID=falso; ${MARK}=1'); $b = [Security.Cryptography.ProtectedData]::Protect($p, $null, 'CurrentUser'); [IO.File]::WriteAllBytes('${file.replaceAll("'", "''")}', [byte[]]([Text.Encoding]::ASCII.GetBytes('YMV1') + $b))`,
  ]);
const app = await launch(exe, {
  env: { YIMUSIC_PLAYER_DEBUG_PORT: String(port) },
  seed: (data) => {
    seal(join(data, "vault.rs.enc"));
    writeFileSync(join(data, "state.json"), JSON.stringify({ account: { isConnected: true, name: "Pessoa Teste", isPremium: true }, prefs: { autoRadio: false }, local_playlists: [{ id: "pl-teste", name: "Mista", tracks: [{ id: A, title: "Faixa", artist: "Teste" }] }] }));
  },
});
const { check } = app;
const hidden = () => fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []).then((l) => l.filter((p) => p.type === "page"));
const ask = async (page, method, params = {}) => {
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  const reply = await new Promise((r) => {
    ws.onmessage = (m) => r(JSON.parse(m.data).result);
    ws.send(JSON.stringify({ id: 1, method, params }));
  });
  ws.close();
  return reply;
};
const settle = async (test, ms = 15000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(250)) if (await test()) return true;
  return false;
};
const page = async (id) => (await hidden()).find((p) => p.url.includes(`v=${id}`));
const opened = (id) =>
  settle(async () => {
    const p = await page(id);
    return p && (await ask(p, "Runtime.evaluate", { expression: `document.readyState !== "loading" && !!document.querySelector("video")`, returnByValue: true }))?.result?.value;
  });
const marked = async (id) => {
  if (!(await opened(id))) return "não abriu";
  const reply = await ask(await page(id), "Network.getCookies", { urls: ["https://music.youtube.com/"] });
  return reply.cookies.some((c) => c.name === MARK);
};
let token = 1000;
const load = (videoId) => app.invoke("player_load", { videoId, autoplay: true, token: ++token, at: 0 });
const prepare = (videoId) => app.invoke("player_preload", { videoId, token });
const stop = async () => {
  await app.invoke("player_cmd", { kind: "stop", value: null });
  await settle(async () => (await hidden()).length === 0, 5000);
};
const has = async (name, id) => {
  const got = await marked(id);
  check(name, got === true, got);
};

const badge = `document.querySelector(".user-profile-avatar-btn")?.title.includes("(Premium)")`;
const toast = (text) => `[...document.querySelectorAll(".app-toast")].some((t) => t.textContent.includes(${JSON.stringify(text)}))`;
const retries = () => {
  const log = join(app.data, "logs", "dev-errors.log");
  return existsSync(log) ? readFileSync(log, "utf8").split("player abriu sem a conta").length - 1 : 0;
};
let mock;
const account = async (status) => {
  if (mock) await app.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: mock });
  const source = `(() => {
    const real = window.fetch;
    window.fetch = async (url, options) =>
      String(url?.url ?? url).endsWith("/auth_get_account")
        ? new Response(${JSON.stringify(JSON.stringify(status))}, { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })
        : real(url, options);
  })()`;
  mock = (await app.send("Page.addScriptToEvaluateOnNewDocument", { source })).identifier;
  await app.send("Page.reload");
  await sleep(800);
  await app.until(`!!document.querySelector(".app-workspace")`);
};
const premium = { is_connected: true, reason: "", message: "", account: { is_connected: true, name: "Pessoa Teste", is_premium: true } };

try {
  await app.send("Page.enable");
  await account({ is_connected: false, reason: "offline", message: "", account: null });
  await sleep(1000);
  check("sem confirmação não há selo", (await app.js(`!!document.querySelector(".user-profile-avatar-btn")`)) && !(await app.js(badge)));
  await account(premium);
  check("selo aparece com a conta confirmada", await app.until(badge));
  await load(A);
  check("página sem conta avisa", await app.until(toast("não reconheceu sua conta"), 30000));
  check("depois de uma única recarga", retries() === 1, retries());
  check("e tira o selo", !(await app.js(badge)));
  await has("primeira música abre com a sessão", A);
  await sleep(2500);
  await prepare(B);
  await has("próxima preparada tem a sessão", B);
  await load(B);
  await has("preparada mantém a sessão ao entrar", B);
  await load(C);
  await has("troca na mesma janela mantém a sessão", C);

  await stop();
  await prepare(A);
  await opened(A);
  await load(C);
  await has("escolher outra depois de só preparar mantém a sessão", C);

  await stop();
  await prepare(B);
  await opened(B);
  await prepare("");
  await settle(async () => (await hidden()).length === 0, 5000);
  await load(A);
  await has("tocar depois de descartar a preparada mantém a sessão", A);
  check("sem novas recargas com a sessão recusada", retries() === 1, retries());

  const held = new WebSocket((await page(A)).webSocketDebuggerUrl);
  await new Promise((r) => (held.onopen = r));
  let id = 0;
  const send = (method, params = {}) =>
    new Promise((r) => {
      const mine = ++id;
      held.addEventListener("message", (m) => JSON.parse(m.data).id === mine && r(JSON.parse(m.data).result));
      held.send(JSON.stringify({ id: mine, method, params }));
    });
  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", {
    source: `(() => {
      let real;
      const seen = () => document.cookie.includes("${MARK}=");
      Object.defineProperty(window, "ytcfg", {
        configurable: true,
        set: (v) => { real = v; },
        get: () => real && new Proxy(real, {
          get: (t, k) => (k === "get" ? (...a) => (a[0] === "LOGGED_IN" ? seen() : t.get(...a)) : typeof t[k] === "function" ? t[k].bind(t) : t[k]),
        }),
      });
    })()`,
  });
  await load(B);
  check("conta reconhecida devolve o selo", await app.until(badge, 15000));
  await send("Network.deleteCookies", { name: MARK, domain: ".youtube.com", path: "/" });
  await load(C);
  check("sessão perdida é reenviada", await settle(() => retries() === 2), retries());
  await sleep(1500);
  await has("e a música abre com ela", C);
  check("sem aviso e com o selo", (await app.js(badge)) && retries() === 2, retries());
  held.close();
  await stop();

  await account({ is_connected: false, reason: "signed-out", message: "", account: null });
  check("sessão vencida tira o selo e mantém a conta", (await app.until(toast("Entre de novo"))) && (await app.js(`!!document.querySelector(".user-profile-avatar-btn")`)) && !(await app.js(badge)));
  await app.click(".user-profile-avatar-btn");
  check("conta mostra Entrar de novo", (await app.until(`!!document.querySelector(".am-relogin")`)) && !(await app.js(`!!document.querySelector(".am-premium")`)));
  if (shots) await app.shot(`${shots}/sessao-vencida.png`);
  await app.click(".am-relogin");
  check("e abre o login", await app.until(`!!document.querySelector("#btn-google-login-native")`));

  const active = join(app.data, "vault.rs.enc");
  const paused = join(app.data, "vault.paused.enc");
  const resume = `document.querySelector("#btn-resume-account")`;
  await account(premium);
  await app.until(badge);
  await app.click(".user-profile-avatar-btn");
  await app.until(`!!document.querySelector("#btn-account-disconnect")`);
  if (shots) await app.shot(`${shots}/conta.png`);
  await app.click("#btn-account-disconnect");
  check("desconectar guarda a sessão", (await app.until(`!!document.querySelector(".header-login-btn")`)) && !existsSync(active) && existsSync(paused));
  check("sem expor o cookie nem o nome", !/SAPISID|Pessoa/.test(readFileSync(paused, "latin1")));
  await app.click(".header-login-btn");
  check("login oferece continuar", await app.until(`${resume}?.textContent.includes("Continuar como Pessoa Teste")`));
  if (shots) await app.shot(`${shots}/continuar.png`);
  await app.click("#btn-resume-account");
  check("sessão recusada pelo Google avisa e continua guardada", (await app.until(`!!document.querySelector(".lg-alert.error") && !${resume}.disabled`, 20000)) && existsSync(paused) && !existsSync(active), await app.js(`document.querySelector(".lg-alert.error")?.textContent`));
  await app.click("#btn-forget-account");
  check("esquecer apaga a sessão guardada", (await app.until(`!${resume}`)) && !existsSync(paused));
  seal(active);
  await app.stop();
  await app.start();
  await app.send("Page.enable");
  mock = undefined;

  await account({ is_connected: false, reason: "revoked", message: "", account: null });
  check("sessão recusada desconecta", await app.until(`!!document.querySelector(".header-login-btn")`));
  await app.click(".playlist-link");
  await app.until(`!!document.querySelector(".local-view .track-row-hit")`);
  await app.js(`document.querySelector(".local-view .track-row-hit").click()`);
  check("e avisa ao tocar sem a conta", (await app.until(toast("vai tocar sem sua conta"))) && (await app.js(`!!document.querySelector(".youtube-dock")`)));
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
