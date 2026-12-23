// M4 parte 3 (app Rust): fila (mover, remover/desfazer, limpar/desfazer, embaralhar), "Tocando agora",
// letras (sincronizada, linha ativa, ajuste salvo, fonte), visualizador (canvas desenhado) e mini-player
// (janela 368×166 sempre por cima e volta ao tamanho). Só leitura na conta.
// Uso: node tests/e2e/m4-ui.mjs <exe-debug> <dataDir> <legacyDir>
import { spawn, execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { silence } from "./audio.mjs";

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9359;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

silence(dataDir);
const child = spawn(exe, [], {
  env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT) },
  stdio: "ignore"
});
let t;
for (let i = 0; i < 100 && !t; i++) {
  await sleep(300);
  try {
    t = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page" && x.url.includes("tauri"));
  } catch {}
}
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const P = new Map();
const errors = [];
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (P.has(d.id)) {
    P.get(d.id)(d);
    P.delete(d.id);
  } else if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails?.exception?.description || "exceção");
};
const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
await send("Runtime.enable");
const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
const waitFor = async (expr, ms = 20000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(250);
  }
  return null;
};
const click = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
const clickText = (sel, tx) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(tx)})); if (!e) return false; e.click(); return true; })()`);
const esc = () => js(`document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))`);
const upcoming = () => js(`[...document.querySelectorAll(".queue-upcoming-section .queue-list > .queue-item .queue-item-title")].map(e => e.textContent)`);
const toastAction = () => js(`(() => { const b = document.querySelector(".app-toast-action"); if (!b) return false; b.click(); return true; })()`);
const winInfo = () => {
  const ps = `Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class W{[DllImport("user32.dll")]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern int GetWindowLong(IntPtr h,int i);public struct R{public int L,T,Ri,B;}}';
    $h=[W]::FindWindow([NullString]::Value,'YiMusic'); $r=New-Object W+R; [void][W]::GetWindowRect($h,[ref]$r); $ex=[W]::GetWindowLong($h,-20);
    "$($r.Ri-$r.L)x$($r.B-$r.T) top=$(($ex -band 8) -ne 0)"`;
  return execFileSync("powershell", ["-NoProfile", "-Command", ps], { encoding: "utf8" }).trim();
};

try {
  await waitFor(`!!document.querySelector(".user-profile-avatar-btn")`, 30000);
  await js(`(async () => { window.__st = null; await window.__TAURI__.event.listen("player:state", (e) => { window.__st = e.payload; }); })()`);
  await js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "daft punk get lucky"); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await waitFor(`document.querySelectorAll(".search-view .top-tracks-table .top-track-row").length > 8`);
  await js(`[...document.querySelectorAll(".search-view .top-tracks-table .top-track-row")].find(r => /Daft Punk/.test(r.querySelector(".track-row-artist")?.textContent) && /^Get Lucky/.test(r.querySelector(".track-row-title-text")?.textContent)).querySelector(".track-row-hit").click()`);
  check("tocando", !!(await waitFor(`window.__st && window.__st.playing && window.__st.currentTime > 2`, 40000)));

  await click('button[title="Fila de Reprodução"]');
  check("fila abre com tocando agora e a seguir", !!(await waitFor(`!!document.querySelector(".queue-drawer") && document.querySelectorAll(".queue-upcoming-section .queue-list > .queue-item").length > 5`)), await js(`document.querySelector(".queue-count-badge")?.textContent`));
  const u0 = await upcoming();
  await js(`document.querySelectorAll(".queue-upcoming-section .queue-list > .queue-item")[1].querySelector('[title="Mover para cima"]').click()`);
  const u1 = await upcoming();
  check("mover para cima", u1[0] === u0[1] && u1[1] === u0[0]);
  await js(`document.querySelectorAll(".queue-upcoming-section .queue-list > .queue-item")[0].querySelector('[title="Remover da fila"]').click()`);
  const u2 = await upcoming();
  check("remover", u2.length === u1.length - 1 && u2[0] === u1[1]);
  await toastAction();
  await sleep(300);
  check("Desfazer devolve no lugar", JSON.stringify(await upcoming()) === JSON.stringify(u1));
  await js(`(() => { const r = document.querySelectorAll(".queue-upcoming-section .queue-list > .queue-item"); const dt = new DataTransfer();
    r[2].dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: dt })); r[0].dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer: dt }));
    r[0].dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt })); r[2].dispatchEvent(new DragEvent("dragend", { bubbles: true, dataTransfer: dt })); return true; })()`);
  await sleep(300);
  check("arrastar reordena", (await upcoming())[0] === u1[2]);
  const before = await upcoming();
  await clickText(".queue-tool-chip", "Embaralhar");
  await sleep(300);
  const shuffled = await upcoming();
  check("embaralhar mexe só o resto", shuffled.length === before.length && JSON.stringify([...shuffled].sort()) === JSON.stringify([...before].sort()) && JSON.stringify(shuffled) !== JSON.stringify(before));
  await clickText(".queue-tool-chip", "Limpar fila");
  await sleep(300);
  check("limpar deixa só a atual", (await upcoming()).length === 0 && (await js(`window.__st.playing`)));
  await toastAction();
  await sleep(300);
  check("Desfazer devolve a fila toda", (await upcoming()).length === shuffled.length);
  await clickText(".queue-tool-chip", "Salvar como playlist");
  check("salvar como playlist: nome sugerido", /^Fila • \d\d\/\d\d\/\d{4}$/.test(await js(`document.querySelector(".queue-save-form input")?.value`)));
  await esc();
  check("Esc fecha a fila", !!(await waitFor(`!document.querySelector(".queue-drawer")`)));

  await click('button[title="Letras Sincronizadas (Karaokê)"]');
  const synced = await waitFor(`document.querySelectorAll(".lyrics-line").length > 5 && document.querySelector(".karaoke-badge")?.textContent.includes("SINCRONIZAÇÃO") ? document.querySelectorAll(".lyrics-line").length : null`, 20000);
  check("letra sincronizada carregada", !!synced, `${synced} linhas`);
  const target = await js(`document.querySelectorAll(".lyrics-line")[5].textContent`);
  await js(`document.querySelectorAll(".lyrics-line")[5].click()`);
  check("clicar na estrofe pula e ela fica ativa", !!(await waitFor(`document.querySelector(".active-line")?.textContent === ${JSON.stringify(target)}`, 10000)), target);
  await click('.lyrics-offset button[title^="Letra adiantada"]');
  await click('.lyrics-offset button[title^="Letra adiantada"]');
  await sleep(900);
  const offsets = JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).lyrics_offsets || {};
  check("ajuste de sincronia salvo por faixa", Object.values(offsets).includes(0.5) && (await js(`document.querySelector(".lyrics-offset-value").textContent`)) === "+0,50 s", JSON.stringify(offsets));
  await js(`(() => { const i = document.querySelector(".lyrics-fontsize input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "40"); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await sleep(900);
  check("tamanho da fonte aplicado e salvo", (await js(`getComputedStyle(document.querySelector(".lyrics-modal-backdrop")).getPropertyValue("--lyrics-font-size").trim()`)) === "40px" && JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).prefs.lyricsFontSize === 40);
  await click(".lyrics-offset-value");
  await esc();
  check("Esc fecha as letras", !!(await waitFor(`!document.querySelector(".lyrics-modal-backdrop")`)));

  await click(".thumb-expand-btn");
  check("Tocando agora abre com capa e letra", !!(await waitFor(`!!document.querySelector(".np-backdrop img.np-cover") && document.querySelectorAll(".np-line").length > 5`)));
  const cover = () => js(`(() => { const e = document.querySelector("img.np-cover"); if (!e) return null; const s = getComputedStyle(e); return { radius: s.borderRadius, anim: s.animationName, state: s.animationPlayState, transform: s.transform, pressed: document.querySelector(".np-spin")?.getAttribute("aria-pressed") }; })()`);
  const savedSpin = () => JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8")).prefs.coverSpin;
  await sleep(600);
  const square = await cover();
  check("capa quadrada e parada por padrão", square?.anim === "none" && square.radius !== "50%" && square.pressed === "false", JSON.stringify(square));
  await click(".np-spin");
  await sleep(900);
  const round = await cover();
  await sleep(300);
  check("botão liga o giro e salva", round?.anim === "np-cover-spin" && round.state === "running" && round.radius === "50%" && round.pressed === "true" && (await cover()).transform !== round.transform && savedSpin() === true, JSON.stringify(round));
  const title0 = await js(`document.querySelector(".np-title").textContent`);
  await click('.np-controls button[title="Próxima"]');
  await waitFor(`document.querySelector(".np-title").textContent !== ${JSON.stringify(title0)} && window.__st?.playing && !!document.querySelector("img.np-cover")`, 40000);
  const next = await cover();
  check("giro continua na próxima faixa", (await js(`document.querySelector(".np-title").textContent`)) !== title0 && next?.anim === "np-cover-spin" && next.state === "running", JSON.stringify(next));
  await click(".np-play");
  await waitFor(`window.__st && !window.__st.playing && !document.querySelector(".np-cover-wrap.playing")`, 6000);
  await sleep(100);
  const held = await cover();
  await sleep(300);
  check("pausar segura o ângulo da capa", held?.state === "paused" && held.transform !== "none" && (await cover()).transform === held.transform, JSON.stringify(held));
  await click(".np-play");
  await waitFor(`window.__st && window.__st.playing`, 8000);
  await click(".np-spin");
  await sleep(900);
  const back = await cover();
  check("desligar volta ao quadrado e salva", back?.anim === "none" && back.radius === square?.radius && savedSpin() === false, JSON.stringify(back));
  const rate0 = await js(`document.querySelector(".np-rate").textContent`);
  await click(".np-rate");
  check("velocidade avança", (await js(`document.querySelector(".np-rate").textContent`)) === "1.25×", `${rate0} → ${await js(`document.querySelector(".np-rate").textContent`)}`);
  await click(".np-rate");
  for (let i = 0; i < 4; i++) await click(".np-rate");
  check("velocidade volta a 1×", (await js(`document.querySelector(".np-rate").textContent`)) === "1×");
  await click(".np-play");
  check("pausar pelo Tocando agora", !!(await waitFor(`window.__st && !window.__st.playing`, 6000)));
  await click(".np-play");
  await waitFor(`window.__st && window.__st.playing`, 8000);
  await esc();
  check("Esc fecha o Tocando agora", !!(await waitFor(`!document.querySelector(".np-backdrop")`)));

  await click('button[title="Espectro Visualizador de Áudio"]');
  await sleep(1500);
  const painted = await js(`(() => { const c = document.querySelector(".visualizer-canvas"); if (!c) return 0; const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 3; i < d.length; i += 4) if (d[i]) n++; return n; })()`);
  check("visualizador desenha as barras", painted > 2000, `${painted} pixels`);
  await esc();
  check("Esc fecha o visualizador", !!(await waitFor(`!document.querySelector(".visualizer-overlay-modal")`)));

  const normal = winInfo();
  await click('button[title="Alternar Mini-Player"]');
  await waitFor(`!!document.querySelector(".mini-player-card")`);
  await sleep(800);
  const mini = winInfo();
  check("mini: janela 368×166 sempre por cima", /^3\d\dx1\d\d top=True$/.test(mini), `${normal} → ${mini}`);
  check("mini: só o cartão visível", await js(`getComputedStyle(document.querySelector(".playerbar")).display === "none"`));
  await click(".mini-play-btn");
  check("mini: pausar", !!(await waitFor(`window.__st && !window.__st.playing`, 6000)));
  await click(".mini-play-btn");
  await waitFor(`window.__st && window.__st.playing`, 8000);
  await click('button[title="Expandir para o App Completo"]');
  await sleep(800);
  check("expandir volta ao tamanho e sem sempre por cima", winInfo() === normal, winInfo());
  check("console sem erro", errors.length === 0, errors.slice(0, 2).join(" | "));
} catch (err) {
  check("roteiro sem exceção", false, String(err));
} finally {
  child.kill();
  console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
  process.exit(0);
}
