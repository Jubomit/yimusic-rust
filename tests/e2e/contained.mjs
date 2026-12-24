import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [exe, shot] = process.argv.slice(2);
const dataDir = mkdtempSync(join(tmpdir(), "yimusic-contained-"));
const VIDEO = "aaaaaaaaaaa";
const library = join(dataDir, "local", "downloads");
mkdirSync(join(library, "audio"), { recursive: true });
const audio = join(library, "audio", `${VIDEO}.webm`);
writeFileSync(audio, Buffer.alloc(2048, 1));
writeFileSync(
  join(library, "index.json"),
  JSON.stringify({ version: 1, tracks: [{ id: VIDEO, title: "Teste", artist: "Teste", ext: "webm", mimeType: "audio/webm", bytes: 2048 }] }),
);
writeFileSync(join(library, "queue.json"), JSON.stringify([{ id: "bbbbbbbbbbb", title: "Fila", artist: "Teste" }]));
const vault = join(dataDir, "vault.rs.enc");
writeFileSync(vault, "sessao-falsa");
writeFileSync(join(dataDir, "state.json"), JSON.stringify({ history: [{ id: VIDEO, title: "Teste", artist: "Teste" }], liked: [{ id: VIDEO, title: "Teste", artist: "Teste" }] }));

const port = await new Promise((resolve, reject) => {
  const server = createServer();
  server.once("error", reject);
  server.listen(0, "127.0.0.1", () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (name, ok, extra = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${!ok && extra ? ` — ${extra}` : ""}`);
};

const child = spawn(exe, [], {
  env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_TEST_NO_REVOKE: "1", YIMUSIC_MAIN_DEBUG_PORT: String(port), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  stdio: "ignore",
});
try {
  const pages = async () => (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter((t) => t.type === "page");
  let target;
  for (let i = 0; i < 60 && !target; i++) {
    await sleep(500);
    target = await pages().then((l) => l[0], () => undefined);
  }
  if (!target) throw new Error("CDP não respondeu");
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const pending = new Map();
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    pending.get(msg.id)?.(msg.result);
    pending.delete(msg.id);
  };
  const send = (method, params = {}) => new Promise((r) => (pending.set(++id, r), ws.send(JSON.stringify({ id, method, params }))));
  const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.value;
  const until = async (expression) => {
    for (let i = 0; i < 40; i++) {
      if (await js(expression)) return true;
      await sleep(250);
    }
    return false;
  };
  const invoke = (cmd, args = {}) =>
    js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then((v) => ({ v }), (e) => ({ code: e?.code ?? String(e) }))`);

  check("abre no modo local", await until(`!!document.querySelector(".home-view")`));
  await js(`document.querySelector('.nav-item[title="Ajustes"]').click()`);
  await until(`!!document.querySelector("#btn-stored")`);
  await js(`document.querySelector("#btn-stored").click()`);
  check("dados antigos aparecem", await until(`!!document.querySelector("#stored-view")`));
  check("tela de login não existe", !(await js(`!!document.querySelector("#btn-google-login-native")`)));
  check("oferece apagar sessão e faixas", await until(`!!document.querySelector("#btn-erase-session") && !!document.querySelector("#btn-erase-downloads")`));
  if (shot) writeFileSync(shot, Buffer.from((await send("Page.captureScreenshot")).data, "base64"));

  for (const [cmd, args] of [
    ["auth_browser_login"],
    ["auth_import_cookie", { cookie: "SAPISID=x; SID=y; __Secure-3PAPISID=z" }],
    ["auth_get_account"],
    ["auth_sync_library"],
    ["ytm_home"],
    ["ytm_search", { query: "teste" }],
    ["downloads_add", { tracks: [{ id: VIDEO, title: "x", artist: "y" }] }],
    ["sync_login_google"],
    ["sync_now"],
  ]) {
    const r = await invoke(cmd, args);
    check(`${cmd} contido`, r?.code === "contained", JSON.stringify(r));
  }
  for (const [cmd, args] of [
    ["player_load", { videoId: VIDEO, autoplay: true, token: 1, at: 0 }],
    ["player_preload", { videoId: VIDEO, token: 1 }],
  ]) {
    const r = await invoke(cmd, args);
    check(`${cmd} recusa vídeo do YouTube`, r?.code === "invalid", JSON.stringify(r));
  }
  const list = (await invoke("downloads_list"))?.v;
  check("fila antiga não é retomada", list?.queue?.length === 0, JSON.stringify(list?.queue));
  check("nenhuma janela oculta", (await pages()).length === 1);
  check("faixa antiga preservada até a pessoa apagar", existsSync(audio));

  check("oferece apagar histórico e curtidas", await until(`!!document.querySelector("#btn-erase-library")`));

  const click = (sel) => js(`document.querySelector(${JSON.stringify(sel)}).click()`);
  const confirmErase = async (sel) => {
    await click(sel);
    const asked = await until(`!!document.querySelector("#contained-warning")`);
    check(`${sel} pede confirmação`, asked);
    await click("#btn-confirm-erase");
    return until(`!document.querySelector(${JSON.stringify(sel)}) && !document.querySelector("#contained-warning")`);
  };
  const locker = spawn("powershell", ["-NoProfile", "-Command", `$f=[IO.File]::Open('${audio}','Open','Read','None'); 'ok'; Start-Sleep 60; $f.Close()`]);
  await new Promise((r) => locker.stdout.once("data", r));
  await click("#btn-erase-downloads");
  await until(`!!document.querySelector("#btn-confirm-erase")`);
  await click("#btn-confirm-erase");
  check("faixa em uso: avisa que nem tudo foi apagado", await until(`!!document.querySelector(".app-toast-error") && !document.querySelector(".app-toast-success")`));
  check("faixa em uso: continua na lista e no disco", (await until(`!!document.querySelector("#btn-erase-downloads")`)) && existsSync(audio));
  const released = new Promise((r) => locker.once("exit", r));
  locker.kill();
  await released;
  check("apagar faixas funciona", (await confirmErase("#btn-erase-downloads")) && !existsSync(audio));
  check("apagar histórico e curtidas funciona", (await confirmErase("#btn-erase-library")) && !((await invoke("store_get_all"))?.v?.history?.length || (await invoke("store_get_all"))?.v?.liked?.length));
  check("apagar sessão funciona", (await confirmErase("#btn-erase-session")) && !existsSync(vault));
  ws.close();
} catch (e) {
  check("execução", false, e.message);
} finally {
  child.kill();
  await sleep(1500);
  rmSync(dataDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
process.exit(failed ? 1 : 0);
