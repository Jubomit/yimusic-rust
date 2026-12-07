// Captura e medição da tela de busca com os CSS reais do app, em Chrome headless.
// Uso: node design-preview/capture-css.mjs <chrome> <saida>
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [chrome, outDir] = process.argv.slice(2);
const PORT = 9413;
const PAGE = new URL("./harness-busca.html", import.meta.url).href;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const checks = [];
const check = (name, ok, extra = "") => {
  const line = `${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`;
  checks.push(line);
  console.log(line);
};

mkdirSync(outDir, { recursive: true });
const profile = join(outDir, ".chrome-profile");

const child = spawn(
  chrome,
  [
    "--headless=new",
    `--remote-debugging-port=${PORT}`,
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--hide-scrollbars=false",
    "--force-device-scale-factor=1",
    "--allow-file-access-from-files",
    "about:blank",
  ],
  { stdio: "ignore" }
);

let target;
for (let i = 0; i < 60 && !target; i++) {
  await sleep(300);
  try {
    target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page");
  } catch {}
}
if (!target) {
  console.error("sem CDP do Chrome");
  child.kill();
  process.exit(1);
}

const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const pending = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (pending.has(d.id)) {
    pending.get(d.id)(d);
    pending.delete(d.id);
  }
};
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = ++id;
    pending.set(i, r);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
const js = async (expression) =>
  (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
const shot = async (name) => {
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(outDir, name), Buffer.from(r.result.data, "base64"));
  console.log(`shot ${join(outDir, name)}`);
};
const resize = (w, h) => send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
const open = async (url) => {
  await send("Page.navigate", { url });
  await sleep(1200);
  await js(`document.fonts.ready.then(() => true)`);
};

// ---------- estado vazio: recentes + populares ----------
await resize(1380, 880);
await open(PAGE);
const empty = await js(`(() => {
  const rows = [...document.querySelectorAll(".search-suggestions-row")];
  const labels = [...document.querySelectorAll(".search-row-label")].map((l) => Math.round(l.getBoundingClientRect().width));
  const recentes = rows.find((r) => r.textContent.includes("RECENTES"));
  const populares = rows.find((r) => r.textContent.includes("POPULARES"));
  const cs = recentes ? getComputedStyle(recentes) : null;
  const chipStyle = (row) => {
    const c = row ? row.querySelector(".search-tag-chip") : null;
    return c ? getComputedStyle(c) : null;
  };
  const recenteChip = chipStyle(recentes);
  const popularChip = chipStyle(populares);
  const clear = document.querySelector(".search-chip-clear");
  return {
    fileiras: rows.length,
    larguraRotulos: labels,
    wrap: cs?.flexWrap,
    overflowX: cs?.overflowX,
    alturaRecentes: recentes ? Math.round(recentes.getBoundingClientRect().height) : 0,
    alturaPopulares: populares ? Math.round(populares.getBoundingClientRect().height) : 0,
    fundoRecente: recenteChip?.backgroundColor,
    fundoPopular: popularChip?.backgroundColor,
    corRecente: recenteChip?.color,
    corPopular: popularChip?.color,
    fundoLimpar: clear ? getComputedStyle(clear).backgroundColor : null,
    rolagemPagina: document.documentElement.scrollWidth - document.documentElement.clientWidth,
  };
})()`);
console.log(JSON.stringify(empty, null, 2));
check("Vazio: duas fileiras", empty.fileiras === 2, `${empty.fileiras}`);
check("Fileiras sem quebra (nowrap)", empty.wrap === "nowrap", String(empty.wrap));
check("Fileiras com scroll horizontal", empty.overflowX === "auto", String(empty.overflowX));
check("Rótulos alinhados na mesma largura", new Set(empty.larguraRotulos).size === 1, empty.larguraRotulos.join("/"));
check("Fileira em uma linha só", empty.alturaRecentes < 44 && empty.alturaPopulares < 44, `${empty.alturaRecentes}px / ${empty.alturaPopulares}px`);
check("Recentes com preenchimento", empty.fundoRecente !== "rgba(0, 0, 0, 0)", String(empty.fundoRecente));
check("Populares sem preenchimento", empty.fundoPopular === "rgba(0, 0, 0, 0)", String(empty.fundoPopular));
check("Populares mais apagados", empty.corPopular !== empty.corRecente, `${empty.corPopular} vs ${empty.corRecente}`);
check("Botão limpar sem preenchimento", empty.fundoLimpar === "rgba(0, 0, 0, 0)", String(empty.fundoLimpar));
check("Sem rolagem horizontal da página", empty.rolagemPagina <= 0, `${empty.rolagemPagina}px`);
await shot("01-busca-vazia.png");

// hover em um chip de recentes
const hoverBox = await js(`(() => { const b = document.querySelector(".search-suggestions-row .search-tag-chip"); const r = b.getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), cor: getComputedStyle(b).backgroundColor }; })()`);
await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: hoverBox.x, y: hoverBox.y });
await sleep(400);
const hovered = await js(`getComputedStyle(document.querySelector(".search-suggestions-row .search-tag-chip")).backgroundColor`);
check("Hover clareia o chip", hovered !== hoverBox.cor, `${hoverBox.cor} -> ${hovered}`);
await shot("02-busca-hover.png");

// ---------- com termo: abas + resultado ----------
await open(PAGE + "?q=daft%20punk");
const pruned = await js(`document.querySelectorAll(".search-suggestions-row").length`);
check("Com termo: fileiras de chip escondidas", pruned === 0, `${pruned}`);
const tab = await js(`(() => {
  const tabs = document.querySelector(".search-tabs");
  const active = document.querySelector(".search-tabs .search-tag-chip.active");
  const idle = [...document.querySelectorAll(".search-tabs .search-tag-chip")].find((b) => !b.classList.contains("active"));
  const cs = getComputedStyle(tabs);
  const a = getComputedStyle(active);
  const i = getComputedStyle(idle);
  return {
    abas: document.querySelectorAll(".search-tabs .search-tag-chip").length,
    bordaInferior: cs.borderBottomWidth,
    ativoFundo: a.backgroundColor,
    ativoRaio: a.borderRadius,
    ativoSombra: a.boxShadow,
    ativoCor: a.color,
    idleCor: i.color,
    raioChipAntigo: getComputedStyle(document.querySelector(".top-result-card")).borderRadius,
  };
})()`);
console.log(JSON.stringify(tab, null, 2));
check("Com termo: abas renderizadas", tab.abas >= 3, `${tab.abas} abas`);
check("Abas com linha inferior", tab.bordaInferior === "1px", String(tab.bordaInferior));
check("Aba ativa sem pill (raio 0)", tab.ativoRaio === "0px", String(tab.ativoRaio));
check("Aba ativa sem preenchimento marrom", tab.ativoFundo === "rgba(0, 0, 0, 0)", String(tab.ativoFundo));
check("Aba ativa com sublinhado vermelho", String(tab.ativoSombra).includes("255, 0, 51"), String(tab.ativoSombra));
check("Aba inativa mais apagada", tab.idleCor !== tab.ativoCor, `${tab.idleCor} vs ${tab.ativoCor}`);
await shot("03-busca-resultados.png");

// ---------- larguras menores ----------
await resize(1024, 720);
await sleep(400);
const narrow = await js(`(() => {
  const tabs = document.querySelector(".search-tabs");
  return { tabsOverflow: tabs.scrollWidth - tabs.clientWidth, docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth };
})()`);
check("1024px: sem rolagem horizontal da página", narrow.docOverflow <= 0, `${narrow.docOverflow}px`);
await shot("04-busca-1024.png");

await open(PAGE + "?q=");
await resize(420, 760);
await sleep(600);
const small = await js(`(() => {
  const label = document.querySelector(".search-row-label");
  const rows = [...document.querySelectorAll(".search-suggestions-row")];
  return {
    larguraRotulo: label ? Math.round(label.getBoundingClientRect().width) : 0,
    alturas: rows.map((r) => Math.round(r.getBoundingClientRect().height)),
    docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
  };
})()`);
console.log(JSON.stringify(small, null, 2));
check("420px: rótulo reduzido", small.larguraRotulo <= 72, `${small.larguraRotulo}px`);
check("420px: fileiras seguem em uma linha", small.alturas.every((h) => h < 44), small.alturas.join("/"));
check("420px: sem rolagem horizontal da página", small.docOverflow <= 0, `${small.docOverflow}px`);
await shot("05-busca-420.png");

console.log("\nResumo:");
for (const c of checks) console.log(c);
const failed = checks.filter((c) => c.startsWith("FAIL")).length;
console.log(failed ? `\n${failed} FALHA(S)` : "\nTUDO PASSOU");
writeFileSync(join(outDir, "checks.txt"), checks.join("\n") + "\n");
child.kill();
await sleep(300);
process.exit(failed ? 1 : 0);
