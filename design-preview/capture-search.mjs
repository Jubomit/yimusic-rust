// Captura da tela de busca pelo CDP do WebView2, para validar o visual.
// Uso: node design-preview/capture-search.mjs <exe-debug> <dataDir> <legacyDir> <saida>
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [exe, dataDir, legacyDir, outDir] = process.argv.slice(2);
if (!exe || !dataDir || !outDir) {
  console.error("uso: node capture-search.mjs <exe> <dataDir> <legacyDir> <outDir>");
  process.exit(2);
}
const PORT = 9412;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const checks = [];
const check = (name, ok, extra = "") => {
  const line = `${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`;
  checks.push(line);
  console.log(line);
};

mkdirSync(outDir, { recursive: true });

const child = spawn(exe, [], {
  env: {
    ...process.env,
    YIMUSIC_DATA_DIR: dataDir,
    ...(legacyDir ? { YIMUSIC_LEGACY_DIR: legacyDir } : {}),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
  },
  stdio: "ignore",
});

let target;
for (let i = 0; i < 80 && !target; i++) {
  await sleep(500);
  try {
    target = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page");
  } catch {}
}
if (!target) {
  console.error("sem CDP");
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
  const file = join(outDir, name);
  writeFileSync(file, Buffer.from(r.result.data, "base64"));
  console.log(`shot ${file}`);
};
const resize = (w, h) => send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
const freeze = () =>
  js(`(() => { if (document.getElementById("capture-freeze")) return true;
    const s = document.createElement("style"); s.id = "capture-freeze";
    s.textContent = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}";
    document.head.appendChild(s); return true; })()`);
const typeSearch = (v) =>
  js(`(() => { const i = document.querySelector(".desktop-search-box input"); if (!i) return "sem busca";
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(v)});
    i.dispatchEvent(new Event("input", { bubbles: true })); return "ok"; })()`);
const waitFor = async (expr, ms = 25000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(200);
  }
  return null;
};

await send("Page.enable");
await send("Runtime.enable");
await resize(1380, 880);

const ready = await waitFor(`!!document.querySelector(".desktop-search-box input")`, 40000);
if (!ready) {
  await shot("00-estado-inicial.png");
  const body = await js(`document.body.innerText.replace(/\\s+/g, " ").slice(0, 300)`);
  console.error(`app não chegou à busca (login?): ${body}`);
  child.kill();
  process.exit(1);
}
await freeze();

// 1. com resultado: fileiras podadas, abas como sublinhado
await typeSearch("daft punk");
const tabsReady = await waitFor(`document.querySelectorAll(".search-tabs .search-tag-chip").length >= 3`);
check("Busca com termo: abas por tipo", Boolean(tabsReady), `${await js(`document.querySelectorAll(".search-tabs .search-tag-chip").length`)} abas`);
const pruned = await js(`document.querySelectorAll(".search-suggestions-row").length`);
check("Busca com termo: fileiras de chip escondidas", pruned === 0, `${pruned} fileira(s)`);
await sleep(800);
await shot("02-busca-resultados.png");

const tabStyle = await js(`(() => {
  const tabs = document.querySelector(".search-tabs");
  const active = document.querySelector(".search-tabs .search-tag-chip.active");
  const idle = [...document.querySelectorAll(".search-tabs .search-tag-chip")].find((b) => !b.classList.contains("active"));
  const cs = tabs ? getComputedStyle(tabs) : null;
  const a = active ? getComputedStyle(active) : null;
  const i = idle ? getComputedStyle(idle) : null;
  return {
    bordaInferior: cs?.borderBottomWidth,
    ativoFundo: a?.backgroundColor,
    ativoSombra: a?.boxShadow,
    ativoCor: a?.color,
    ativoRaio: a?.borderRadius,
    idleFundo: i?.backgroundColor,
    idleCor: i?.color,
    textoAtivo: active?.textContent,
  };
})()`);
console.log(JSON.stringify(tabStyle, null, 2));
check("Abas com linha inferior", tabStyle.bordaInferior === "1px", String(tabStyle.bordaInferior));
check("Aba ativa sem pill (raio 0)", tabStyle.ativoRaio === "0px", String(tabStyle.ativoRaio));
check("Aba ativa sem preenchimento", tabStyle.ativoFundo === "rgba(0, 0, 0, 0)", String(tabStyle.ativoFundo));
check("Aba ativa com sublinhado vermelho", String(tabStyle.ativoSombra).includes("255, 0, 51"), String(tabStyle.ativoSombra));
check("Aba inativa mais apagada", tabStyle.idleCor !== tabStyle.ativoCor, `${tabStyle.idleCor} vs ${tabStyle.ativoCor}`);

// 2. tela de busca com termo vazio: fileiras de recentes + populares
await typeSearch("");
const rows = await waitFor(`document.querySelectorAll(".search-suggestions-row").length >= 2`);
check("Busca vazia: recentes + populares renderizados", Boolean(rows), `${await js(`document.querySelectorAll(".search-suggestions-row").length`)} fileira(s)`);
await sleep(700);
await shot("01-busca-vazia.png");

const empty = await js(`(() => {
  const rows = [...document.querySelectorAll(".search-suggestions-row")];
  const labels = [...document.querySelectorAll(".search-row-label")].map((l) => Math.round(l.getBoundingClientRect().width));
  const recentes = rows.find((r) => r.textContent.includes("RECENTES"));
  const populares = rows.find((r) => r.textContent.includes("POPULARES"));
  const rowStyle = recentes ? getComputedStyle(recentes) : null;
  const ghost = populares ? getComputedStyle(populares.querySelector(".search-tag-chip")) : null;
  const filled = recentes ? getComputedStyle(recentes.querySelector(".search-tag-chip")) : null;
  return {
    fileiras: rows.length,
    larguraRotulos: labels,
    wrap: rowStyle?.flexWrap,
    overflowX: rowStyle?.overflowX,
    alturaRecentes: recentes ? Math.round(recentes.getBoundingClientRect().height) : 0,
    alturaPopulares: populares ? Math.round(populares.getBoundingClientRect().height) : 0,
    fundoPopular: ghost?.backgroundColor,
    fundoRecente: filled?.backgroundColor,
    corPopular: ghost?.color,
    corRecente: filled?.color,
  };
})()`);
console.log(JSON.stringify(empty, null, 2));
check("Fileiras sem quebra de linha", empty.wrap === "nowrap", String(empty.wrap));
check("Fileiras com scroll horizontal", empty.overflowX === "auto", String(empty.overflowX));
check("Rótulos com a mesma largura", new Set(empty.larguraRotulos).size === 1, empty.larguraRotulos.join("/"));
check("Fileiras em uma linha (altura < 44px)", empty.alturaRecentes < 44 && empty.alturaPopulares < 44, `${empty.alturaRecentes}px / ${empty.alturaPopulares}px`);
check("Populares sem preenchimento", empty.fundoPopular === "rgba(0, 0, 0, 0)", String(empty.fundoPopular));
check("Recentes com preenchimento", empty.fundoRecente !== "rgba(0, 0, 0, 0)", String(empty.fundoRecente));
check("Populares mais apagados que recentes", empty.corPopular !== empty.corRecente, `${empty.corPopular} vs ${empty.corRecente}`);

// 3. largura intermediária: nada estoura
await resize(1024, 720);
await sleep(500);
await shot("03-busca-1024.png");
const narrow = await js(`(() => {
  const tabs = document.querySelector(".search-tabs");
  const view = document.querySelector(".search-view");
  return {
    viewWidth: view ? Math.round(view.getBoundingClientRect().width) : 0,
    tabsOverflow: tabs ? tabs.scrollWidth - tabs.clientWidth : 0,
    docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
  };
})()`);
console.log(JSON.stringify(narrow, null, 2));
check("Sem rolagem horizontal na página em 1024px", narrow.docOverflow <= 0, `${narrow.docOverflow}px`);

// 4. termo vazio de novo, largura de celular
await typeSearch("");
await resize(420, 760);
await sleep(700);
await shot("04-busca-420.png");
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
check("Rótulo menor em tela estreita", small.larguraRotulo <= 72, `${small.larguraRotulo}px`);
check("Sem rolagem horizontal na página em 420px", small.docOverflow <= 0, `${small.docOverflow}px`);

console.log("\nResumo:");
for (const c of checks) console.log(c);
const failed = checks.filter((c) => c.startsWith("FAIL")).length;
console.log(failed ? `\n${failed} FALHA(S)` : "\nTUDO PASSOU");
writeFileSync(join(outDir, "checks.txt"), checks.join("\n") + "\n");
child.kill();
await sleep(400);
process.exit(failed ? 1 : 0);
