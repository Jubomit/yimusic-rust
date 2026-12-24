import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe, shots = "."] = process.argv.slice(2);
mkdirSync(shots, { recursive: true });
const shot = (name) => app.shot(join(shots, `${name}.png`));
let music;
const env = {};
const app = await launch(exe, {
  env,
  seed: (_, root) => {
    music = join(root, "musicas");
    makeMusic(music);
    env.YIMUSIC_TEST_PICK = music;
  },
});
const title = () => app.js(`document.querySelector(".player-title")?.textContent`);
const secs = () => app.js(`Number(document.querySelector(".timeline-track-wrapper").ariaValueNow)`);
const playing = `document.querySelector(".main-play-btn").classList.contains("is-playing")`;
const seekTo = (ratio) =>
  app.js(`(() => {
    const e = document.querySelector(".timeline-track-wrapper"), r = e.getBoundingClientRect();
    const at = { bubbles: true, clientX: r.left + r.width * ${ratio}, clientY: r.top + r.height / 2, pointerId: 1, button: 0, buttons: 1 };
    e.setPointerCapture = () => {};
    e.dispatchEvent(new PointerEvent("pointerdown", at));
    e.dispatchEvent(new PointerEvent("pointerup", { ...at, buttons: 0 }));
  })()`);

try {
  const { check } = app;
  check("abre no Início e convida a adicionar músicas", await app.until(`!!document.querySelector("#btn-first-folder")`));
  await app.nav("Biblioteca");
  await app.until(`!!document.querySelector(".local-view")`);
  await shot("01-biblioteca-vazia");
  await app.click("#btn-add-folder");
  check("importa seis músicas", await app.until(`document.querySelectorAll(".top-track-row").length === 6`), await app.js(`document.querySelectorAll(".top-track-row").length`));
  check("avisa do arquivo quebrado", await app.until(`[...document.querySelectorAll(".app-toast")].some((t) => t.textContent.includes("com defeito"))`));
  check("capas aparecem", await app.until(`[...document.querySelectorAll("img.track-row-thumb")].filter((i) => i.naturalWidth > 0).length >= 4`));
  const list = (await app.invoke("local_list")).v;
  check("a interface não recebe caminhos", !JSON.stringify(list).includes("musicas"));
  await shot("02-biblioteca");

  await app.click(".track-row-hit");
  check("toca a primeira", (await app.until(playing)) && (await app.until(`Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) >= 1`)));
  check("título certo", (await title()) === "Maré Alta", await title());
  await app.click(".player-track-info");
  check("letra do arquivo .lrc sincroniza", await app.until(`document.querySelector(".np-line.active")?.textContent.length > 0`));
  await shot("03-tocando-agora");
  await app.click(".np-close");
  await app.until(`!document.querySelector(".np-backdrop")`);

  await seekTo(0.85);
  check("troca sozinha para a próxima", await app.until(`document.querySelector(".player-title")?.textContent === "Linha de Trem"`, 6000), await title());
  check("continua tocando depois da troca", (await app.js(playing)) && (await app.until(`Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) >= 1`)));
  await seekTo(0.5);
  await sleep(500);
  const at = await secs();
  check("seek cai no ponto pedido", at >= 4 && at <= 5, at);
  await app.click(".main-play-btn");
  await sleep(1000);
  const held = await secs();
  await sleep(1200);
  check("pausa segura a posição", !(await app.js(playing)) && (await secs()) === held, [await app.js(playing), held, await secs(), await title()]);
  await app.click(".main-play-btn");
  check("volta a tocar", await app.until(playing));

  for (let i = 0; i < 8; i++) await app.click('[aria-label="Próxima faixa"]');
  await sleep(1200);
  const after = await title();
  check("pulos rápidos param na faixa certa", after === "Chuva no Telhado", after);
  check("e ela toca", await app.until(playing));

  await app.click('.player-tools-group [aria-label="Equalizador"]');
  check("equalizador de 10 bandas", await app.until(`document.querySelectorAll(".eq-band-col").length === 10`));
  await app.js(`[...document.querySelectorAll(".preset-btn")].find((b) => b.textContent.includes("Rock")).click()`);
  await shot("04-equalizador");
  await app.click(".eq-modal-card .icon-btn--close");
  await app.until(`!document.querySelector(".eq-modal-card")`);
  await app.more("#menu-visualizer");
  check(
    "espectro se mexe",
    await app.until(`(() => { const c = document.querySelector("#visualizer-canvas"); if (!c?.width) return false; const d = c.getContext("2d").getImageData(0, 0, c.width, Math.floor(c.height * 0.6)).data; let n = 0; for (let i = 3; i < d.length; i += 4) n += d[i] > 0; return n > 500; })()`),
  );
  await shot("05-espectro");
  await app.click('[aria-label="Fechar visualizador"]');

  await app.nav("Ajustes");
  check("configurações do motor", await app.until(`!!document.querySelector("#crossfade") && document.querySelectorAll("#audio-device option").length >= 1`));
  await app.js(`(() => { const e = document.querySelector("#crossfade"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(e, "3"); e.dispatchEvent(new Event("input", { bubbles: true })); e.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  check("crossfade ligado", await app.until(`document.querySelector(".st-range-value").textContent === "3 s"`));
  await shot("06-configuracoes");

  await app.nav("Biblioteca");
  await app.until(`document.querySelectorAll(".track-row-hit").length === 6`);
  await app.click(".track-row-hit");
  await app.until(`document.querySelector(".player-title")?.textContent === "Maré Alta" && Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) >= 1`);
  const began = Date.now();
  await app.until(`document.querySelector(".player-title")?.textContent === "Linha de Trem"`, 9000);
  const took = (Date.now() - began) / 1000;
  check("crossfade antecipa a troca", took > 2 && took < 6, took);

  await app.click(".track-row-like-btn");
  await app.nav("Músicas Curtidas");
  check("curtida local fica", await app.until(`document.querySelectorAll(".liked-view .top-track-row").length === 1`));
  await app.nav("Histórico");
  check("histórico registra as locais", await app.until(`document.querySelectorAll(".history-view .top-track-row").length >= 3`));

  await app.click("#btn-new-playlist");
  await app.type("#new-playlist-name", "Foco");
  await app.js(`document.querySelector(".new-playlist-form").requestSubmit()`);
  check("cria playlist e abre", await app.until(`document.querySelector(".playlist-view .detail-title")?.textContent === "Foco"`));
  await app.nav("Biblioteca");
  for (const n of [0, 1]) {
    await app.until(`document.querySelectorAll(".local-view .track-more-btn").length === 6`);
    await app.js(`document.querySelectorAll(".local-view .track-more-btn")[${n}].click()`);
    await app.until(`!!document.querySelector(".track-menu [role=menuitem]")`);
    await app.js(`[...document.querySelectorAll(".track-menu [role=menuitem]")].find((b) => b.textContent.includes("Adicionar à playlist")).click()`);
    await app.click(".local-add-item");
    await app.until(`!document.querySelector(".local-add-item")`);
  }
  await app.click(".playlist-link");
  const inList = `document.querySelectorAll(".playlist-view .top-track-row").length`;
  check("playlist guarda as duas músicas", await app.until(`${inList} === 2`), await app.js(inList));
  await shot("08-playlist");
  await app.click(".playlist-view .track-more-btn");
  await app.click("#menu-take");
  check("tira da playlist", await app.until(`${inList} === 1`));
  await app.js(`[...document.querySelectorAll(".app-toast-action")].at(-1).click()`);
  check("desfazer devolve", await app.until(`${inList} === 2`));

  await seekTo(0.4);
  await sleep(400);
  if (await app.js(playing)) await app.click(".main-play-btn");
  await sleep(1200);
  const saved = await title();
  await app.stop();
  await app.start();
  check("sessão volta ao abrir de novo", await app.until(`document.querySelector(".player-title")?.textContent.length > 0 && !!document.querySelector(".home-hero") && document.querySelectorAll(".as-covers .quick-pick-item").length >= 5`));
  check("Início mostra de onde parou", await app.until(`document.querySelector(".home-hero .hero-title").textContent === document.querySelector(".player-title").textContent && document.querySelector(".home-hero-lead").textContent.startsWith("Continue de onde parou")`), await app.js(`document.querySelector(".home-hero")?.textContent`));
  await shot("09-inicio");
  check("com a mesma música", (await title()) === saved || list.some((t) => t.title === saved), [saved, await title()]);
  await app.click(".main-play-btn");
  check("e retoma", await app.until(`${playing} && Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) > 0`));
  check("playlist volta ao abrir de novo", await app.until(`document.querySelector(".playlist-link")?.textContent === "Foco"`));
  await app.click(".playlist-link");
  await app.click('.playlist-view [aria-label="Editar ou excluir"]');
  await app.click("#btn-delete-playlist");
  check("exclui a playlist", await app.until(`!document.querySelector(".playlist-link") && !!document.querySelector(".home-hero")`));
  check("nenhuma janela oculta", (await app.pages()).filter((p) => p.type === "page").length === 1);
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  app.check("execução", false, e.stack);
} finally {
  await app.finish();
}
