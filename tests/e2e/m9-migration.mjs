// M9 no app Rust: 1ª abertura sem state.json importa do app antigo o localStorage (preferências, curtidas, tema,
// prefs do Windows), o cofre e as preferências de privacidade, sem tocar na pasta de origem; com state.json já existente não reimporta.
// Uso: node tests/e2e/m9-migration.mjs <exe-debug> <tmpBase> <legacyDir>
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, readFileSync, writeFileSync, statSync, readdirSync } from "node:fs";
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
  const env = { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, YIMUSIC_MAIN_DEBUG_PORT: String(port) };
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
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (P.has(d.id)) { P.get(d.id)(d); P.delete(d.id); } };
  const js = async (e) => (await new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method: "Runtime.evaluate", params: { expression: e, awaitPromise: true, returnByValue: true } })); })).result?.result?.value;
  const waitFor = async (e, ms = 20000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { const v = await js(e); if (v) return v; await sleep(250); } return null; };
  return { child, js, waitFor, close: () => ws.close() };
}

const snapshot = (dir) => {
  const out = [];
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) { if (["Local Storage", "leveldb"].includes(e.name) || d !== legacyDir) walk(p); }
      else if (/vault|security|\.ldb$|\.log$|MANIFEST|CURRENT/.test(e.name)) out.push(`${p}:${statSync(p).size}:${statSync(p).mtimeMs}`);
    }
  };
  walk(dir);
  return out.sort().join("\n");
};

const dir = join(base, "m9");
let app;
try {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const before = snapshot(legacyDir);
  app = await launch(dir, 9421);
  check("app abre com a sessão importada", !!(await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000)));
  await sleep(1500);
  const state = JSON.parse(readFileSync(join(dir, "state.json"), "utf8"));
  check("localStorage importado para o state.json", ["prefs", "theme", "liked", "desktop_prefs"].every((k) => k in state), Object.keys(state).join(","));
  check("curtidas do app antigo", Array.isArray(state.liked) && state.liked.length > 0, String(state.liked?.length));
  check("tema importado aplicado", (await app.js(`document.documentElement.dataset.theme`)) === state.theme || state.theme === "auto", `${state.theme}`);
  check("pasta do app antigo intacta (só leitura)", snapshot(legacyDir) === before);
  app.close();
  app.child.kill();
  await sleep(2000);

  const s2 = JSON.parse(readFileSync(join(dir, "state.json"), "utf8"));
  s2.theme = s2.theme === "light" ? "oled" : "light";
  writeFileSync(join(dir, "state.json"), JSON.stringify(s2));
  app = await launch(dir, 9422);
  await app.waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 40000);
  await sleep(1000);
  check("2ª abertura não reimporta", JSON.parse(readFileSync(join(dir, "state.json"), "utf8")).theme === s2.theme);
  app.close();
  app.child.kill();
  await sleep(2000);
} catch (e) {
  check("execução", false, e.stack);
  app?.child.kill();
} finally {
  rmSync(dir, { recursive: true, force: true });
  const pass = results.filter((r) => r.startsWith("PASS")).length;
  console.log(`\n${pass}/${results.length} PASS`);
  process.exit(pass === results.length ? 0 : 1);
}
