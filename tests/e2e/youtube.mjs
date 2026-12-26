import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { launch, makeMusic, sleep } from "./harness.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const [exe, shots = "."] = process.argv.slice(2);
mkdirSync(shots, { recursive: true });
const VIDEO = "M7lc1UVf-VE";
const env = {};
const app = await launch(exe, {
  env,
  seed: (_, root) => {
    makeMusic(join(root, "musicas"));
    env.YIMUSIC_TEST_PICK = join(root, "musicas");
  },
});
const { check } = app;
const shot = (name) => app.shot(join(shots, `${name}.png`));
const powershell = (file, ...args) =>
  execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(HERE, file), ...args], { encoding: "utf8" }).trim();
const media = (title, action) => JSON.parse(powershell("media.ps1", "-Title", title, ...(action ? ["-Action", action] : [])));
const show = (action) => {
  const now = powershell("window.ps1", "-ProcessId", String(app.child.pid), "-Action", action);
  if (now.startsWith("True") !== (action === "minimize")) throw new Error(`janela não respondeu a ${action}: ${now}`);
  if (!now.endsWith("True")) console.log(`(${action}: ${now})`);
};
const playing = `document.querySelector(".main-play-btn").classList.contains("is-playing")`;
const past = (n) => `Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) >= ${n}`;
const title = () => app.js(`document.querySelector(".player-title")?.textContent`);
const paste = async (link) => {
  await app.nav("YouTube");
  await app.until(`!!document.querySelector("#youtube-link")`);
  await app.js(`(() => { const e = document.querySelector("#youtube-link"); e.value = ${JSON.stringify(link)}; e.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await sleep(150);
  await app.click(`.youtube-form button[type="submit"]`);
};

try {
  await app.nav("Biblioteca");
  await app.click("#btn-add-folder");
  await app.until(`document.querySelectorAll(".track-row-hit").length === 6`);
  await app.click(".track-row-hit");
  await app.until(`${playing} && ${past(1)}`);
  const shown = media("Maré Alta");
  check("Windows mostra a música", shown?.artist === "Coral do Porto" && shown.status === "Playing" && shown.seconds > 7, shown);
  check("com a capa", shown?.cover === true);
  media("Maré Alta", "pause");
  check("tecla de mídia pausa", await app.until(`!${playing}`));
  await app.click(".main-play-btn");
  await app.until(playing);
  show("minimize");
  await app.until(`document.querySelector(".player-title")?.textContent !== "Maré Alta"`, 10000);
  await sleep(500);
  const hidden = await title();
  check("minimizado, passa para a próxima", hidden !== "Maré Alta" && (await app.js(playing)), hidden);
  show("restore");
  await sleep(600);

  await paste("não é link");
  check("recusa texto que não é link", await app.until(`[...document.querySelectorAll(".app-toast")].some((t) => t.textContent.includes("Cole o link"))`));
  await paste(`https://www.youtube.com/watch?v=${VIDEO}`);
  check("player oficial aparece", await app.until(`!!document.querySelector(".youtube-frame")`));
  const size = await app.js(`(() => { const r = document.querySelector(".youtube-frame").getBoundingClientRect(); return [r.width, r.height]; })()`);
  check("com 480×270 ou mais", size[0] >= 479 && size[1] >= 269, size);
  const ran = await app.until(`${playing} && ${past(2)}`, 25000);
  check("vídeo toca e o tempo anda", ran, [await title(), await app.js(`[...document.querySelectorAll(".app-toast")].map((t) => t.textContent).join("|")`)]);
  check("título vem do YouTube", await app.until(`document.querySelector(".player-title").textContent !== "Vídeo do YouTube"`), await title());
  await shot("07-youtube");
  const covered = await app.js(`(() => { const r = document.querySelector(".youtube-frame").getBoundingClientRect(); return [[.1,.1],[.9,.1],[.5,.5],[.1,.9],[.9,.9]].every(([x, y]) => document.elementFromPoint(r.left + r.width * x, r.top + r.height * y)?.id === "youtube-frame"); })()`);
  check("nada cobre o vídeo", covered);
  await app.click('[aria-label="Fila de reprodução"]');
  await app.until(`!!document.querySelector(".queue-drawer-backdrop")`);
  await sleep(400);
  check("nem a fila aberta", await app.js(`(() => { const r = document.querySelector(".youtube-frame").getBoundingClientRect(); return document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)?.id === "youtube-frame"; })()`));
  await shot("08-youtube-com-fila");
  await app.click(".queue-close-btn");
  check("equalizador desativado no YouTube", await app.js(`document.querySelector('.player-tools-group [aria-label="Equalizador"]').disabled`));
  await app.click(".main-play-btn");
  check("pausa pelo app", await app.until(`!${playing}`));
  await sleep(800);
  const held = await app.js(`document.querySelector(".timeline-track-wrapper").ariaValueNow`);
  await sleep(1500);
  check("e fica pausado", (await app.js(`document.querySelector(".timeline-track-wrapper").ariaValueNow`)) === held);
  await app.click(".main-play-btn");
  check("volta a tocar", await app.until(`${playing} && Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) > ${held}`, 8000));
  show("minimize");
  check("minimizar pausa o vídeo", await app.until(`!${playing}`, 4000));
  show("restore");
  await sleep(800);
  await app.nav("Biblioteca");
  await app.until(`document.querySelectorAll(".local-view .track-row-hit").length === 6`);
  await app.click(".track-row-hit");
  check("trocar para música local fecha o vídeo", (await app.until(`!document.querySelector(".youtube-frame")`)) && (await app.until(`${playing} && ${past(1)}`)));
  await app.nav("Histórico");
  await app.until(`document.querySelectorAll(".history-view .track-row-hit").length >= 3`);
  const mixed = await app.js(`(() => { const rows = [...document.querySelectorAll(".history-view .top-track-row")]; const i = rows.findIndex((r) => r.textContent.includes("YouTube Developers")); if (i < 1) return false; rows[i - 1].querySelector(".track-row-hit").click(); return rows[i - 1].querySelector(".track-row-title-text").textContent; })()`);
  await app.until(`document.querySelector(".player-title").textContent === ${JSON.stringify(mixed)} && ${playing} && ${past(1)}`);
  check("fila mista: da música local para o vídeo", mixed && (await app.until(`!!document.querySelector(".youtube-frame") && ${playing} && document.querySelector(".player-title").textContent.includes("YouTube Developers") && ${past(1)}`, 40000)), [mixed, await title(), await app.js(`[document.querySelector(".main-play-btn").className, document.querySelector(".timeline-track-wrapper").ariaValueNow, !!document.querySelector(".youtube-frame"), document.visibilityState, [...document.querySelectorAll(".app-toast")].map((t) => t.textContent)]`)]);
  await paste("aaaaaaaaaaa");
  check("vídeo indisponível é explicado", await app.until(`[...document.querySelectorAll(".app-toast")].some((t) => /removido|não permite|link inválido|YouTube/.test(t.textContent) && /Pulando|Erro/.test(t.textContent))`, 15000), await app.js(`[...document.querySelectorAll(".app-toast")].map((t) => t.textContent).join("|")`));
  await sleep(1500);
  check("e a fila segue", (await title()) !== "Vídeo do YouTube", await title());
  await app.nav("Ajustes");
  await app.click("#btn-stored");
  check("dados antigos acessíveis", await app.until(`!!document.querySelector("#stored-view")`));
  await shot("09-dados-antigos");
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
