import { renameSync } from "node:fs";
import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe] = process.argv.slice(2);
let music;
const env = {};
const app = await launch(exe, {
  env,
  seed: (_, root) => {
    music = join(root, "musicas");
    makeMusic(join(music, "Disco"));
    env.YIMUSIC_TEST_PICK = music;
  },
});
const { check } = app;
const playing = `document.querySelector(".main-play-btn").classList.contains("is-playing")`;
const rows = `document.querySelectorAll(".local-view .track-row-hit").length`;
const field = `document.querySelector(".desktop-search-box input")`;
const list = async () => (await app.invoke("local_list")).v;
const press = async (key, code, vk, text) => {
  const base = { key, code, windowsVirtualKeyCode: vk };
  await app.send("Input.dispatchKeyEvent", { ...base, type: text ? "keyDown" : "rawKeyDown", text });
  await app.send("Input.dispatchKeyEvent", { ...base, type: "keyUp" });
};
const space = () => press(" ", "Space", 32, " ");
const mouse = async (selector) => {
  await app.js(`new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))`);
  await sleep(150);
  const [x, y] = await app.js(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
  for (const type of ["mousePressed", "mouseReleased"]) await app.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
};
const write = async (text, wait) => {
  for (const c of text) {
    await press(c, `Key${c.toUpperCase()}`, c.toUpperCase().charCodeAt(0), c);
    await sleep(wait);
  }
};

try {
  await app.nav("Biblioteca");
  await app.click("#btn-add-folder");
  check("importa seis músicas", await app.until(`${rows} === 6`));

  await app.js(`[...document.querySelectorAll(".local-view .track-row-hit")].find((b) => b.ariaLabel.includes("Chuva no Telhado")).scrollIntoView()`);
  await app.js(`[...document.querySelectorAll(".local-view .track-row-hit")].find((b) => b.ariaLabel.includes("Chuva no Telhado")).id = "alvo"`);
  await mouse("#alvo");
  check("clique toca", await app.until(playing));
  await sleep(800);
  await space();
  check("Espaço pausa depois do clique", await app.until(`!${playing}`, 3000));
  await space();
  check("e volta a tocar", await app.until(playing, 3000));
  await press("m", "KeyM", 77, "m");
  check("M silencia depois do clique", await app.until(`!!document.querySelector('.player-tools-group [aria-label="Desmutar"]')`, 3000), await app.js(`document.querySelector(".player-tools-group").innerHTML.match(/aria-label="[^"]*"/g)`));
  await press("m", "KeyM", 77, "m");
  await app.js(`document.querySelector("#alvo").focus()`);
  await press("Tab", "Tab", 9);
  await app.js(`document.querySelector('.player-tools-group [aria-label="Equalizador"]').focus()`);
  await space();
  check("Espaço aciona o botão focado pelo teclado", await app.until(`!!document.querySelector(".eq-modal-card")`, 3000));
  check("sem pausar a música", await app.js(playing));
  await app.click(".eq-modal-card .icon-btn--close");
  await app.until(`!document.querySelector(".eq-modal-card")`);

  await mouse(".desktop-search-box input");
  await write("chuva", 280);
  check("busca digitada devagar fica inteira", (await app.js(`${field}.value`)) === "chuva", await app.js(`${field}.value`));
  check("foco continua na busca", await app.js(`document.activeElement === ${field}`));
  check("lista filtra", await app.until(`${rows} === 1`));
  check("letras não acionam atalhos", await app.js(playing));
  await app.js(`document.querySelector(".search-clear-btn").click()`);
  check("limpar na barra de título limpa a biblioteca", await app.until(`${field}.value === "" && ${rows} === 6`));

  await app.invoke("player_cmd", { kind: "stop", value: null });
  await sleep(500);
  const before = (await list()).map((t) => t.id).sort();
  renameSync(join(music, "Disco"), join(music, "Disco novo"));
  const moved = (await app.invoke("local_refresh")).v;
  check("pasta renomeada não duplica", moved?.moved === 6 && moved.added === 0, moved);
  check("e as músicas são as mesmas", JSON.stringify((await list()).map((t) => t.id).sort()) === JSON.stringify(before));
  await app.until(`${rows} === 6`);
  await app.click(".local-view .track-row-hit");
  check("e tocam no lugar novo", await app.until(`${playing} && Number(document.querySelector(".timeline-track-wrapper").ariaValueNow) >= 1`));
  await app.invoke("local_remove", { ids: [before[0]] });
  await app.invoke("local_refresh");
  check("música removida não volta", (await list()).length === 5, (await list()).length);

  const clock = `Number(document.querySelector(".timeline-track-wrapper").ariaValueNow)`;
  await app.js(`[...document.querySelectorAll(".local-view .track-row-hit")].find((b) => b.ariaLabel.includes("Chuva no Telhado")).click()`);
  check("toca antes do erro", await app.until(`${playing} && ${clock} >= 1 && ${clock} < 8`));
  const refused = await app.invoke("player_load", { videoId: `local-${"0".repeat(16)}`, autoplay: true, token: 999999, at: 0 });
  check("faixa ausente é recusada", !!refused.code, refused);
  await sleep(500);
  const stopped = await app.js(clock);
  await sleep(2500);
  check("e a faixa anterior para", (await app.js(clock)) === stopped, [stopped, await app.js(clock)]);

  await app.nav("Ajustes");
  await app.click("#btn-stored");
  await app.click("#btn-erase-library");
  await app.until(`!!document.querySelector("#btn-confirm-erase")`);
  await app.js(`document.querySelector("#btn-confirm-erase").click(); document.querySelector('.nav-item[title="Biblioteca"]').click()`);
  check("sai da tela durante a exclusão", await app.until(`!document.querySelector("#stored-view")`));
  check("a exclusão termina e avisa", await app.until(`!!document.querySelector(".app-toast-success")`));
  const left = (await app.invoke("store_get_all")).v;
  check("nada do histórico sobra no disco", !left.history?.length && !left.liked?.length, left.history);
  await app.nav("Ajustes");
  await app.click("#btn-stored");
  check("a tela volta sem o item apagado", await app.until(`!!document.querySelector("#stored-view") && !document.querySelector("#btn-erase-library") && !document.querySelector("#btn-confirm-erase")`));
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
