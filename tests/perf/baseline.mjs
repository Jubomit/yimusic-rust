// Linha de base de desempenho do app Rust: tempo até a UI com a conta, memória (yimusic.exe + processos do
// WebView2 dos perfis dele) parada, depois de 25 trocas de faixa e ao fim de uma sessão tocando.
// Uso: node tests/perf/baseline.mjs <exe> <tmpBase> <legacyDir> [minutos da sessão, padrão 20]
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const [exe, base, legacyDir, minutesArg = "20"] = process.argv.slice(2);
const minutes = Number(minutesArg);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const dir = join(base, "perf");
rmSync(dir, { recursive: true, force: true });
mkdirSync(dir, { recursive: true });

const memory = () => {
  const needle = dir.replace(/\\/g, "\\\\").replace(/'/g, "''");
  const out = execFileSync("powershell", ["-NoProfile", "-Command",
    `$p = Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'yimusic.exe' -and $_.CommandLine -match 'yimusic' -or ($_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*${needle}*') }; ` +
    `"{0} {1}" -f [math]::Round(($p | Measure-Object WorkingSetSize -Sum).Sum / 1MB), $p.Count`], { encoding: "utf8" }).trim().split(" ");
  return { mb: Number(out[0]), procs: Number(out[1]) };
};

const t0 = Date.now();
const child = spawn(exe, [], { env: { ...process.env, YIMUSIC_DATA_DIR: dir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9431" }, stdio: "ignore" });
let t;
for (let i = 0; i < 200 && !t; i++) { await sleep(100); try { t = (await (await fetch("http://127.0.0.1:9431/json")).json()).find((x) => x.type === "page" && x.url.includes("tauri")); } catch {} }
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const P = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (P.has(d.id)) { P.get(d.id)(d); P.delete(d.id); } };
const js = async (e) => (await new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method: "Runtime.evaluate", params: { expression: e, awaitPromise: true, returnByValue: true } })); })).result?.result?.value;
const call = (c, a = {}) => js(`window.__TAURI__.core.invoke(${JSON.stringify(c)}, ${JSON.stringify(a)}).then(v => ({ ok: true, v }), e => ({ ok: false, e }))`);
while (!(await js(`!!document.querySelector(".user-profile-avatar-btn")`))) await sleep(50);
const startup = Date.now() - t0;
await sleep(5000);
const idle = memory();

const tracks = [];
for (const q of ["daft punk", "coldplay", "the weeknd", "queen"]) {
  for (const tr of (await call("ytm_search", { query: q })).v?.tracks || []) if (!tracks.some((x) => x.id === tr.id)) tracks.push(tr);
  if (tracks.length >= 25) break;
}
const switchTimes = [];
for (const tr of tracks.slice(0, 25)) {
  const s = Date.now();
  await js(`window.__perfPlay = null; window.__TAURI__.event.listen("player:state", (e) => { if (e.payload.playing && e.payload.videoId === ${JSON.stringify(tr.id)} && !window.__perfPlay) window.__perfPlay = Date.now(); }); true`);
  await call("player_load", { videoId: tr.id, autoplay: true });
  let ok = false;
  for (let i = 0; i < 100 && !ok; i++) { await sleep(100); ok = !!(await js(`window.__perfPlay`)); }
  switchTimes.push(ok ? Date.now() - s : null);
  await sleep(2000);
}
const after25 = memory();
const sorted = switchTimes.filter((x) => x != null).sort((a, b) => a - b);
const median = sorted[Math.floor(sorted.length / 2)];

await call("player_load", { videoId: tracks[0].id, autoplay: true });
await sleep(minutes * 60_000);
const end = memory();
console.log(JSON.stringify({ startupMs: startup, idle, after25, switchMedianMs: median, switchOk: `${sorted.length}/25`, sessionMinutes: minutes, end }, null, 2));
ws.close();
child.kill();
await sleep(2000);
rmSync(dir, { recursive: true, force: true });
process.exit(0);
