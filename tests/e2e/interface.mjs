import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe, shots] = process.argv.slice(2);
const env = {};
const app = await launch(exe, {
  env,
  seed: (_, root) => {
    env.YIMUSIC_TEST_PICK = join(root, "musicas");
    makeMusic(join(root, "musicas", "Disco"));
  },
});
const { check } = app;
const shot = (name) => shots && app.shot(`${shots}/${name}.png`);
const ready = `!!document.querySelector(".home-view")`;
const width = `Math.round(document.querySelector(".sidebar").getBoundingClientRect().width)`;
const collapsed = `document.querySelector(".sidebar").classList.contains("collapsed")`;
const chord = async (key, code, vk, modifiers) => {
  for (const type of ["rawKeyDown", "keyUp"]) await app.send("Input.dispatchKeyEvent", { type, key, code, windowsVirtualKeyCode: vk, modifiers });
};
const mouse = async (type, [x, y]) => app.send("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" ? "none" : "left", clickCount: type === "mouseMoved" ? 0 : 1 });
const middle = (sel) => app.js(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
const watch = (sel) =>
  app.js(`(() => {
    window.__trail = [];
    window.__watching = true;
    const step = () => {
      window.__trail.push([...document.querySelectorAll(${JSON.stringify(sel)})].map((e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }));
      if (window.__watching) requestAnimationFrame(step);
    };
    step();
  })()`);
const drift = () =>
  app.js(`(() => {
    window.__watching = false;
    const [first, ...rest] = window.__trail;
    return { icons: first.length, frames: rest.length, max: Math.max(0, ...rest.flatMap((f) => f.map(([x, y], i) => (first[i] ? Math.hypot(x - first[i][0], y - first[i][1]) : 999)))) };
  })()`);
const steady = async (name, sel, act) => {
  await watch(sel);
  await act();
  await sleep(500);
  const moved = await drift();
  check(name, moved?.icons > 0 && moved.frames > 5 && moved.max < 0.6, moved);
};
const press = async (sel) => {
  const at = await middle(sel);
  await mouse("mouseMoved", at);
  await sleep(120);
  await mouse("mousePressed", at);
  await sleep(120);
  await mouse("mouseReleased", at);
};

try {
  await app.until(ready);
  await app.send("Emulation.setFocusEmulationEnabled", { enabled: true });
  check("logo novo carrega", await app.until(`document.querySelector("img.logo-badge").naturalWidth > 0`));
  check("botão de recolher aparece sem passar o mouse", (await app.js(`getComputedStyle(document.querySelector(".sidebar-collapse-btn")).opacity`)) === "1");
  if (await app.js(collapsed)) await app.click(".sidebar-collapse-btn");
  await sleep(500);
  const icons = ".sidebar-collapse-btn svg, .nav-icon, .sidebar-section-header > svg";
  await steady("ícones do menu parados ao recolher", icons, () => press(".sidebar-collapse-btn"));
  check("menu recolhe", await app.until(`${width} === 72`, 2000), await app.js(width));
  await shot("menu-recolhido");
  await app.stop();
  await app.start();
  await app.until(ready);
  await app.send("Emulation.setFocusEmulationEnabled", { enabled: true });
  check("menu continua recolhido ao reabrir", await app.js(collapsed));
  await sleep(500);
  await chord("b", "KeyB", 66, 2);
  check("Ctrl+B expande", await app.until(`${width} === 236`, 3000), await app.js(width));
  await steady("ícones do menu parados ao clicar", icons, () => press('.nav-item[title="Histórico"]'));
  await app.nav("Biblioteca");
  await app.click("#btn-add-folder");
  await app.click("#library-songs .track-row-hit");
  await app.until(`document.querySelector(".main-play-btn").classList.contains("is-playing")`);
  await sleep(500);
  await steady("pausar sem mover o ícone", ".main-play-btn .pp-icon", () => press(".main-play-btn"));
  await steady("tocar sem mover o ícone", ".main-play-btn .pp-icon", () => press(".main-play-btn"));
  await mouse("mouseMoved", [500, 300]);
  const repeat = `document.querySelectorAll(".player-buttons-row .icon-btn")[3]`;
  const looks = [];
  for (let i = 0; i < 3; i++) {
    looks.push(await app.js(`[getComputedStyle(${repeat}).color, ${repeat}.querySelectorAll("path").length, ${repeat}.classList.contains("toggle-on")].join()`));
    await shot(`repetir-${i}`);
    await app.js(`${repeat}.click()`);
    await sleep(350);
  }
  check("repetir tem três aparências", new Set(looks).size === 3, looks);
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
