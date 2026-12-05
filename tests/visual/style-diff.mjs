// Compara duas capturas de tests/visual/style-snapshot.mjs.
// Uso: node tests/visual/style-diff.mjs <dirA> <dirB> [--html saida.html] [--max N] [--json]
//   Agrupa as diferenças por tela/tema/propriedade e imprime um resumo.
//   --html  gera uma página com as PNGs lado a lado das telas com diferença
//   --max   exemplos por grupo (padrão 3)
//   --json  imprime o resultado completo em JSON
// Sai 0 se não há diferença de estilo, 1 se há.
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const argv = process.argv.slice(2);
const opt = (name) => {
  const i = argv.indexOf(name);
  return i === -1 ? undefined : argv.splice(i, 2)[1];
};
const htmlOut = opt("--html");
const max = Number(opt("--max") ?? 3);
const asJson = argv.includes("--json");
const [dirA, dirB] = argv.filter((a) => !a.startsWith("--"));
if (!dirA || !dirB) {
  console.error("uso: node tests/visual/style-diff.mjs <dirA> <dirB> [--html saida.html] [--max N] [--json]");
  process.exit(2);
}

function shots(dir) {
  const out = new Map();
  for (const scene of readdirSync(dir)) {
    const sd = join(dir, scene);
    if (!statSync(sd).isDirectory()) continue;
    for (const f of readdirSync(sd)) if (f.endsWith(".json")) out.set(`${scene}/${f.slice(0, -5)}`, join(sd, f));
  }
  return out;
}
const A = shots(dirA);
const B = shots(dirB);
const keys = [...new Set([...A.keys(), ...B.keys()])].sort();

const result = [];
let totalChanges = 0;
for (const key of keys) {
  const [scene, theme] = key.split("/");
  const entry = { scene, theme, onlyIn: null, added: [], removed: [], props: {}, samePng: null };
  if (!A.has(key) || !B.has(key)) {
    entry.onlyIn = A.has(key) ? "A" : "B";
    result.push(entry);
    continue;
  }
  const ea = JSON.parse(readFileSync(A.get(key), "utf8")).elements || {};
  const eb = JSON.parse(readFileSync(B.get(key), "utf8")).elements || {};
  for (const p of Object.keys(ea)) if (!(p in eb)) entry.removed.push(p);
  for (const p of Object.keys(eb)) if (!(p in ea)) entry.added.push(p);
  for (const p of Object.keys(ea)) {
    if (!(p in eb)) continue;
    const pa = ea[p];
    const pb = eb[p];
    for (const k of new Set([...Object.keys(pa), ...Object.keys(pb)])) {
      const va = pa[k] ?? "";
      const vb = pb[k] ?? "";
      if (va === vb) continue;
      (entry.props[k] ||= []).push({ path: p, a: va, b: vb });
      totalChanges++;
    }
  }
  const pngA = A.get(key).replace(/\.json$/, ".png");
  const pngB = B.get(key).replace(/\.json$/, ".png");
  if (existsSync(pngA) && existsSync(pngB)) entry.samePng = readFileSync(pngA).equals(readFileSync(pngB));
  entry.pngA = pngA;
  entry.pngB = pngB;
  result.push(entry);
}

const changed = result.filter((e) => e.onlyIn || e.added.length || e.removed.length || Object.keys(e.props).length);
if (asJson) {
  console.log(JSON.stringify(changed, null, 2));
} else {
  const short = (s) => (s.length > 110 ? "…" + s.slice(-109) : s);
  const val = (s) => (s === "" ? "(neutro)" : s.length > 70 ? s.slice(0, 69) + "…" : s);
  for (const e of changed) {
    if (e.onlyIn) {
      console.log(`## ${e.scene}/${e.theme}: só em ${e.onlyIn}`);
      continue;
    }
    const n = Object.values(e.props).reduce((s, l) => s + l.length, 0);
    console.log(`## ${e.scene}/${e.theme}: ${n} mudança(s), +${e.added.length}/-${e.removed.length} elementos${e.samePng ? ", PNG idêntica" : ""}`);
    for (const [k, list] of Object.entries(e.props).sort((x, y) => y[1].length - x[1].length)) {
      console.log(`  ${k}: ${list.length}`);
      for (const d of list.slice(0, max)) console.log(`    ${short(d.path)}\n      ${val(d.a)}  ->  ${val(d.b)}`);
    }
    for (const p of e.removed.slice(0, max)) console.log(`  - ${short(p)}`);
    for (const p of e.added.slice(0, max)) console.log(`  + ${short(p)}`);
  }
  // Resumo por propriedade somando todas as telas e temas.
  const byProp = {};
  for (const e of changed) for (const [k, l] of Object.entries(e.props)) byProp[k] = (byProp[k] || 0) + l.length;
  const top = Object.entries(byProp).sort((x, y) => y[1] - x[1]);
  console.log(
    `\nresumo: ${keys.length} capturas, ${changed.length} com diferença, ${totalChanges} mudanças de propriedade` +
      (top.length ? ` — ${top.map(([k, n]) => `${k}=${n}`).join(" ")}` : "")
  );
}

if (htmlOut) {
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const img = (p) => (p && existsSync(p) ? `<img src="${pathToFileURL(resolve(p)).href}">` : "<p>(sem PNG)</p>");
  const sections = changed
    .filter((e) => !e.onlyIn)
    .map((e) => {
      const rows = Object.entries(e.props)
        .flatMap(([k, l]) => l.slice(0, 20).map((d) => `<tr><td>${esc(k)}</td><td class="p">${esc(d.path)}</td><td>${esc(d.a)}</td><td>${esc(d.b)}</td></tr>`))
        .join("");
      return `<section><h2>${esc(e.scene)} / ${esc(e.theme)}${e.samePng ? " (PNG idêntica)" : ""}</h2>
<div class="pair"><figure><figcaption>A</figcaption>${img(e.pngA)}</figure><figure><figcaption>B</figcaption>${img(e.pngB)}</figure></div>
<details><summary>${Object.values(e.props).reduce((s, l) => s + l.length, 0)} mudanças, +${e.added.length}/-${e.removed.length} elementos</summary>
<table><tr><th>propriedade</th><th>elemento</th><th>A</th><th>B</th></tr>${rows}</table></details></section>`;
    })
    .join("\n");
  writeFileSync(
    htmlOut,
    `<!DOCTYPE html><meta charset="utf-8"><title>style-diff</title>
<style>body{font:13px system-ui;background:#111;color:#ddd;margin:20px}.pair{display:flex;gap:8px}figure{margin:0;flex:1}img{width:100%;border:1px solid #333}
table{border-collapse:collapse;width:100%}td,th{border:1px solid #333;padding:2px 6px;vertical-align:top}.p{font-family:monospace;word-break:break-all;max-width:480px}</style>
<h1>${esc(resolve(dirA))} vs ${esc(resolve(dirB))}</h1>${sections || "<p>sem diferenças</p>"}`
  );
  console.log(`html: ${htmlOut}`);
}
process.exit(changed.length ? 1 : 0);
