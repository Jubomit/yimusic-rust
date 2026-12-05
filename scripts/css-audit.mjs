// Orçamento de literais do design system: conta, por arquivo de
// crates/yimusic-ui/public/styles/*.css, valores escritos à mão onde já existe
// token. Comentários e definições de custom property (--x: ...) não contam.
//
// Uso: node scripts/css-audit.mjs           compara com scripts/css-budget.json;
//                                           sai 1 se algum contador (arquivo+categoria) subiu
//      node scripts/css-audit.mjs --write   grava o budget com a contagem atual
//      node scripts/css-audit.mjs --list    lista cada literal contado (arquivo:linha)
//
// Categorias:
//   hex         cor #rgb/#rrggbb/#rrggbbaa em qualquer valor
//   rgb         rgb()/rgba() em qualquer valor
//   font-size   font-size sem var() (inherit/keywords não contam)
//   font-weight font-weight numérico
//   radius      border-*radius sem var(), exceto 50%, 0 e inherit
//   spacing     cada Npx em padding/margin/gap sem var(), exceto 0 e 1px
//   duration    cada duração em transition/animation fora de var(), exceto 0,
//               0.01ms (reduced-motion) e animações de laço com >= 1s
//   z-index     z-index sem var() (auto não conta)
//   box-shadow  box-shadow sem var(), exceto none
//
// Arquivo novo (fora do budget) conta tudo como subida. Arquivo do budget que
// sumiu do disco é ignorado. Ao baixar contadores, rode --write para apertar.
import { readFileSync, readdirSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const DIR = join(ROOT, "crates/yimusic-ui/public/styles");
const BUDGET = join(ROOT, "scripts/css-budget.json");
const CATS = ["hex", "rgb", "font-size", "font-weight", "radius", "spacing", "duration", "z-index", "box-shadow"];

// Remove var(...) com parênteses aninhados (o fallback também é token).
function stripVars(v) {
  let out = "";
  for (let i = 0; i < v.length; ) {
    if (v.startsWith("var(", i)) {
      let depth = 0;
      let j = i + 3;
      for (; j < v.length; j++) {
        if (v[j] === "(") depth++;
        else if (v[j] === ")" && --depth === 0) break;
      }
      out += " ";
      i = j + 1;
    } else out += v[i++];
  }
  return out;
}

function toMs(n, unit) {
  return unit === "s" ? parseFloat(n) * 1000 : parseFloat(n);
}

function audit(css) {
  // Comentários viram espaços preservando as quebras de linha (para --list).
  css = css.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
  const counts = Object.fromEntries(CATS.map((c) => [c, 0]));
  const hits = [];
  const add = (cat, line, text) => {
    counts[cat]++;
    hits.push({ cat, line, text });
  };
  // Declaração = prop: valor terminado em ; ou } (seletores terminam em {).
  const re = /([-\w]+)\s*:\s*([^;{}]+)(?=[;}])/g;
  let m;
  while ((m = re.exec(css))) {
    const prop = m[1].toLowerCase();
    if (prop.startsWith("--")) continue;
    const raw = m[2].trim().replace(/\s*!important\s*$/i, "");
    const line = css.slice(0, m.index).split("\n").length;
    const val = stripVars(raw);
    const hasVar = raw.includes("var(");
    const show = `${prop}: ${raw}`;

    for (const h of val.match(/#[0-9a-fA-F]{3,8}(?![\w-])/g) || []) if ([4, 5, 7, 9].includes(h.length)) add("hex", line, show);
    for (const _ of val.match(/\brgba?\(/gi) || []) add("rgb", line, show);

    if (prop === "font-size" && !hasVar && /\d/.test(raw)) add("font-size", line, show);
    if (prop === "font-weight" && /^\d+$/.test(raw)) add("font-weight", line, show);
    if (/^border(-[a-z]+)*-radius$/.test(prop) && !hasVar && !["50%", "0", "inherit"].includes(raw)) add("radius", line, show);
    if (/^(padding|margin)(-[a-z]+)*$|^(row-|column-)?gap$/.test(prop)) {
      for (const px of val.match(/-?\d*\.?\d+px\b/g) || []) if (!/^-?0*\.?0+px$/.test(px) && px !== "1px") add("spacing", line, show);
    }
    if (/^(transition|animation)(-[a-z]+)*$/.test(prop)) {
      const loop = prop.startsWith("animation");
      for (const d of val.matchAll(/(?<![\w.-])(\d*\.?\d+)(ms|s)\b/g)) {
        const ms = toMs(d[1], d[2]);
        if (ms === 0 || ms === 0.01 || (loop && ms >= 1000)) continue;
        add("duration", line, show);
      }
    }
    if (prop === "z-index" && !hasVar && raw !== "auto") add("z-index", line, show);
    if (prop === "box-shadow" && !hasVar && raw !== "none") add("box-shadow", line, show);
  }
  return { counts, hits };
}

const files = readdirSync(DIR)
  .filter((f) => f.endsWith(".css"))
  .sort();
const current = {};
const allHits = {};
for (const f of files) {
  const { counts, hits } = audit(readFileSync(join(DIR, f), "utf8"));
  current[f] = counts;
  allHits[f] = hits;
}
const total = (obj) => Object.values(obj).reduce((s, c) => s + CATS.reduce((a, k) => a + (c[k] || 0), 0), 0);

if (process.argv.includes("--list")) {
  for (const f of files) for (const h of allHits[f]) console.log(`${f}:${h.line} [${h.cat}] ${h.text}`);
}

if (process.argv.includes("--write")) {
  writeFileSync(BUDGET, JSON.stringify(current, null, 2) + "\n");
  console.log(`css-audit: budget gravado (${files.length} arquivos, ${total(current)} literais)`);
  process.exit(0);
}

if (!existsSync(BUDGET)) {
  console.error("css-audit: scripts/css-budget.json ausente; rode com --write");
  process.exit(2);
}
const budget = JSON.parse(readFileSync(BUDGET, "utf8"));
const rose = [];
let lowered = 0;
for (const f of files) {
  for (const k of CATS) {
    const cur = current[f][k];
    const max = budget[f]?.[k] ?? 0;
    if (cur > max) rose.push(`  ${f} ${k}: ${max} -> ${cur} (+${cur - max})`);
    else if (cur < max) lowered++;
  }
}
const budgetTotal = total(Object.fromEntries(Object.entries(budget).filter(([f]) => files.includes(f))));
const curTotal = total(current);
if (rose.length) {
  console.log("css-audit: literais acima do budget (use o token; veja --list):");
  console.log(rose.join("\n"));
}
const perCat = CATS.map((k) => `${k}=${files.reduce((s, f) => s + current[f][k], 0)}`).join(" ");
console.log(`css-audit: total ${curTotal} (budget ${budgetTotal}) — ${perCat}`);
if (!rose.length && lowered) console.log(`css-audit: ${lowered} contador(es) abaixo do budget; rode --write para apertar`);
process.exit(rose.length ? 1 : 0);
