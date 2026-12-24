import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { launch, makeMusic, sleep } from "../e2e/harness.mjs";

const [exe, minutesArg = "30"] = process.argv.slice(2);
const minutes = Number(minutesArg);
const E2E = join(dirname(fileURLToPath(import.meta.url)), "../e2e");
const port = await new Promise((resolve) => {
  const s = createServer().listen(0, "127.0.0.1", () => {
    const { port } = s.address();
    s.close(() => resolve(port));
  });
});
const env = { YIMUSIC_PLAYER_DEBUG_PORT: String(port) };
const account = { isConnected: true, name: "Pessoa Teste" };
const app = await launch(exe, {
  env,
  seed: (data, root) => {
    env.YIMUSIC_TEST_PICK = join(root, "musicas");
    makeMusic(join(env.YIMUSIC_TEST_PICK, "Disco"));
    writeFileSync(join(data, "vault.rs.enc"), "sessao-falsa");
    writeFileSync(join(data, "state.json"), JSON.stringify({ account }));
  },
});
const { check } = app;
const shell = (script) => execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
const usage = () => {
  const needle = app.root.replaceAll("'", "''");
  const [mb, cpu, count] = shell(
    `$p = Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -eq ${app.child.pid} -or ($_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*${needle}*') }; $q = Get-Process -Id $p.ProcessId -ErrorAction Ignore; '{0} {1} {2}' -f [math]::Round(($q | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB), [math]::Round(($q | Measure-Object CPU -Sum).Sum * 1000), $q.Count`,
  ).split(" ").map(Number);
  return { mb, cpu, count };
};
const now = () =>
  app.js(`({ title: document.querySelector(".player-title")?.textContent, time: Number(document.querySelector(".timeline-track-wrapper")?.ariaValueNow ?? 0), ad: !!document.querySelector(".player-artist")?.textContent.includes("Anúncio"), playing: document.querySelector(".main-play-btn").classList.contains("is-playing") })`);

try {
  await app.nav("Biblioteca");
  await app.js(`[...document.querySelectorAll(".library-switch button")].at(-1).click()`);
  await app.click("#btn-add-folder");
  await app.until(`document.querySelectorAll(".local-view .track-row-hit").length === 6`);
  const local = (await app.invoke("local_list")).v.find((t) => t.title === "Chuva no Telhado");
  await sleep(1500);
  await app.stop();
  const file = join(app.data, "state.json");
  const online = ["dQw4w9WgXcQ", "9bZkp7q19f0", "4D7u5KF7SP8"].map((id) => ({ id, title: `Faixa ${id}`, artist: "Teste" }));
  const tracks = [online[0], local, online[1], online[2]];
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), account, prefs: { repeat: "all" }, local_playlists: [{ id: "pl-teste", name: "Longa", tracks }] }));
  await app.start();
  await app.click(".playlist-link");
  await app.click(".local-view .track-row-hit");
  const heard = async (ms) => app.until(`document.querySelector(".main-play-btn").classList.contains("is-playing") && !document.querySelector(".player-artist")?.textContent.includes("Anúncio") && Number(document.querySelector(".timeline-track-wrapper")?.ariaValueNow) >= 2`, ms);
  const opened = Date.now();
  check("começa a tocar", await heard(300000), await now());
  console.log(`(som em ${Math.round((Date.now() - opened) / 1000)} s, com anúncios)`);

  const needle = join(app.data, "local", "webview-player").replaceAll("'", "''");
  shell(`Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*${needle}*' -and $_.CommandLine -like '*--type=renderer*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`);
  await sleep(4000);
  check("volta a tocar depois que a janela oculta cai", await heard(300000), await now());

  execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(E2E, "window.ps1"), "-ProcessId", String(app.child.pid), "-Action", "minimize"]);
  const start = Date.now();
  const titles = new Map();
  const memory = [];
  let last = await now();
  let before = usage();
  let stuck = 0;
  let worst = 0;
  let ads = 0;
  while (Date.now() - start < minutes * 60000) {
    await sleep(60000);
    const s = await now();
    const u = usage();
    const same = s.title === last.title && s.time === last.time && !s.ad;
    stuck = !s.playing || same ? stuck + 1 : 0;
    worst = Math.max(worst, stuck);
    titles.set(s.title, (titles.get(s.title) ?? 0) + 1);
    memory.push(u.mb);
    if (s.ad) ads++;
    if (memory.length % 10 === 1) console.log(`${Math.round((Date.now() - start) / 60000)} min | ${s.title} ${s.time}s anuncio=${s.ad} | ${u.mb} MB ${u.count} proc | cpu ${((u.cpu - before.cpu) / 600).toFixed(1)}% de 1 núcleo`);
    before = u;
    last = s;
    if (stuck >= 4) {
      console.log("parado:", s);
      break;
    }
  }
  const mean = (l) => Math.round(l.reduce((a, b) => a + b, 0) / l.length);
  const third = Math.max(1, Math.floor(memory.length / 3));
  console.log("faixas:", Object.fromEntries(titles), "| memória início/fim:", mean(memory.slice(0, third)), mean(memory.slice(-third)), "MB");
  check("nunca parou por mais de um minuto", worst <= 1, worst);
  console.log(`${ads} de ${memory.length} leituras em anúncio`);
  check("trocou de música sozinho", titles.size >= 3, titles.size);
  check("memória estável", mean(memory.slice(-third)) <= mean(memory.slice(0, third)) * 1.25);
  check("sem erro no console", app.errors.length === 0, app.errors.slice(0, 3));
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
