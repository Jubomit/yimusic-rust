import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe] = process.argv.slice(2);
const VIDEO = "dQw4w9WgXcQ";
const NEXT = "9bZkp7q19f0";
const port = await new Promise((resolve) => {
  const s = createServer().listen(0, "127.0.0.1", () => {
    const { port } = s.address();
    s.close(() => resolve(port));
  });
});
const env = { YIMUSIC_PLAYER_DEBUG_PORT: String(port) };
const app = await launch(exe, {
  env,
  seed: (data, root) => {
    const music = join(root, "musicas");
    makeMusic(join(music, "Disco"));
    env.YIMUSIC_TEST_PICK = music;
    writeFileSync(join(data, "vault.rs.enc"), "sessao-falsa");
    writeFileSync(
      join(data, "state.json"),
      JSON.stringify({
        account: { isConnected: true, name: "Pessoa Teste" },
        prefs: { historyEnabled: true, repeat: "off", autoRadio: false },
        local_playlists: [{ id: "pl-teste", name: "Mista", tracks: [VIDEO, NEXT].map((id) => ({ id, title: `Faixa ${id}`, artist: "Teste", cover: `https://i.ytimg.com/vi/${id}/mqdefault.jpg` })) }],
      }),
    );
  },
});
const { check } = app;
const playing = `document.querySelector(".main-play-btn").classList.contains("is-playing")`;
const time = `Number(document.querySelector(".timeline-track-wrapper")?.ariaValueNow ?? 0)`;
const title = `document.querySelector(".player-title")?.textContent`;
const hidden = () => fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []).then((l) => l.filter((p) => p.type === "page"));
const inside = async (expression) => {
  const page = (await hidden()).find((p) => p.url.includes("music.youtube.com"));
  if (!page) return undefined;
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  const value = await new Promise((r) => {
    ws.onmessage = (m) => r(JSON.parse(m.data).result?.result?.value);
    ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  });
  ws.close();
  return value;
};
const settle = async (test, ms) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(300)) if (await test()) return true;
  return false;
};
const song = `!document.querySelector(".player-artist")?.textContent.includes("Anúncio")`;
const skipper = setInterval(() => app.js(`document.querySelector(".skip-ad-btn")?.click()`), 1000);
const row = (n) => app.js(`document.querySelectorAll(".local-view .track-row-hit")[${n}].click()`);
const mixed = async () => {
  await app.js(`document.querySelector(".playlist-link").click()`);
  await app.until(`document.querySelector(".detail-title")?.textContent === "Mista"`);
};

try {
  check("nenhuma janela oculta antes de usar o YouTube", (await app.until(`!!document.querySelector(".playlist-link")`)) && (await hidden()).length === 0);
  await mixed();
  const start = Date.now();
  await row(0);
  await sleep(300);
  await app.invoke("player_cmd", { kind: "seek", value: 40 });
  check("YouTube toca pela janela oculta", await app.until(`${playing} && ${song} && ${time} >= 2`, 150000), await inside(`document.body.innerText.slice(0, 200)`));
  console.log(`(som em ${((Date.now() - start) / 1000).toFixed(1)} s, com anúncios)`);
  check("seek pedido antes da música vale quando ela começa", await app.until(`${time} >= 40 && ${time} < 60`, 5000), await app.js(time));
  check("sem o quadro do player oficial", !(await app.js(`!!document.querySelector(".youtube-dock")`)));
  check("uma janela oculta só", (await hidden()).length === 1);
  check("equalizador liberado", await app.js(`!document.querySelector('[aria-label="Equalizador"]').disabled`));

  const media = (action = "") => JSON.parse(execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "media.ps1"), "-Title", `Faixa ${VIDEO}`, "-Action", action], { encoding: "utf8" }));
  const shown = media();
  check("Windows mostra a música do YouTube, com capa", shown?.artist === "Teste" && shown.cover === true, shown);
  media("pause");
  check("tecla de mídia pausa o YouTube", await app.until(`!${playing}`, 5000));
  await app.click(".main-play-btn");
  await app.until(playing, 5000);

  await app.click(".main-play-btn");
  check("pausa", await settle(() => inside(`document.querySelector("video").paused`), 5000));
  await sleep(2500);
  check("continua pausado", !(await app.js(playing)));
  await app.click(".main-play-btn");
  check("volta a tocar", await settle(() => inside(`!document.querySelector("video").paused`), 5000));
  await app.invoke("player_cmd", { kind: "seek", value: 100 });
  check("seek chega ao ponto", await app.until(`${time} >= 100 && ${time} < 110`, 8000), await app.js(time));
  await app.invoke("player_cmd", { kind: "eq", value: [6, 0, 0, 0, 0, 0, 0, 0, 0, 6] });
  await app.invoke("player_cmd", { kind: "volume", value: 0.3 });
  await sleep(1500);
  check("ajustes de som não interrompem", await app.js(playing));

  check("janela oculta descansa enquanto toca", (await inside("document.visibilityState")) === "hidden");
  await app.click(".main-play-btn");
  check("pausa em descanso", await settle(() => inside(`document.querySelector("video").paused`), 5000));
  await sleep(1500);
  const held = await app.js(time);
  await app.click(".main-play-btn");
  check("e volta do mesmo ponto", await app.until(`${playing} && ${time} > ${held} && ${time} < ${held + 6}`, 8000), await app.js(time));
  const kept = await app.js(time);
  const profile = join(app.data, "local", "webview-player").replaceAll("'", "''");
  execFileSync("powershell", ["-NoProfile", "-Command", `Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*${profile}*' -and $_.CommandLine -like '*--type=renderer*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`]);
  await sleep(2000);
  check("depois de uma queda, retoma a mesma música", await app.until(`${title} === "Faixa ${VIDEO}" && ${playing} && ${song} && ${time} > ${kept} && ${time} < ${kept + 30}`, 200000), await app.js(`[${title}, ${time}]`));

  const page = (await hidden()).find((p) => p.url.includes("music.youtube.com"));
  const cut = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (cut.onopen = r));
  cut.send(JSON.stringify({ id: 1, method: "Network.enable" }));
  cut.send(JSON.stringify({ id: 2, method: "Network.setBlockedURLs", params: { urls: ["*googlevideo.com*"] } }));
  await sleep(500);
  await app.invoke("player_cmd", { kind: "seek", value: 190 });
  await sleep(12000);
  const frozen = await inside(`document.querySelector("video").readyState < 3`);
  console.log(frozen ? "(rede cortada: a música travou)" : "(rede cortada: a música já estava carregada)");
  cut.send(JSON.stringify({ id: 3, method: "Network.setBlockedURLs", params: { urls: [] } }));
  await sleep(200);
  cut.close();
  check("e ela volta sozinha", await app.until(`${title} === "Faixa ${VIDEO}" && ${playing} && ${song} && ${time} > 185`, 200000), await app.js(`[${title}, ${time}]`));

  await app.nav("Biblioteca");
  await app.js(`[...document.querySelectorAll(".library-switch button")].at(-1).click()`);
  await app.click("#btn-add-folder");
  await app.until(`document.querySelectorAll(".local-view .track-row-hit").length === 6`);
  await row(3);
  check("música local assume", await app.until(`${title} === "Chuva no Telhado" && ${playing} && ${time} >= 1`));
  check("janela oculta fecha", await settle(async () => (await hidden()).length === 0, 5000));

  await mixed();
  for (const n of [0, 1, 0, 1]) {
    await row(n);
    await sleep(250);
  }
  check("trocas rápidas param na última", await app.until(`${title} === "Faixa ${NEXT}" && ${playing} && ${song} && ${time} >= 1`, 90000), await app.js(title));
  check("e só ela está aberta", (await hidden()).length === 1 && (await inside("location.search"))?.includes(NEXT));

  await row(0);
  await app.until(`${playing} && ${song} && ${time} >= 1`, 90000);
  const length = await app.js(`Number(document.querySelector(".timeline-track-wrapper").ariaValueMax)`);
  await app.invoke("player_cmd", { kind: "seek", value: length - 25 });
  check("próxima é preparada antes do fim", await settle(async () => (await hidden()).length === 2, 20000));
  const change = Date.now() + 40000;
  check("e entra quando a atual acaba", await app.until(`${title} === "Faixa ${NEXT}"`, change - Date.now()));
  check("tocando", await app.until(`${playing} && ${song} && ${time} >= 1`, 90000));
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  clearInterval(skipper);
  await app.finish();
}
