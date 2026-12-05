// Equivalência de CSS entre duas versões: resolve var(--token) em cada tema e compara
// as declarações (contexto @media + seletor + propriedade) como multiconjunto.
// Uso: node scripts/css-equiv.mjs <refA> [refB]   (ref = commit/branch; refB omitido = árvore de trabalho)
//      --json  imprime as diferenças em JSON
// Saída 0 = equivalente; 1 = há diferença (listada). Ignora a ordem das regras e o arquivo onde estão.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const DIR = "crates/yimusic-ui/public/styles";
const args = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const asJson = process.argv.includes("--json");
const [refA, refB] = args;
if (!refA) {
  console.error("uso: node scripts/css-equiv.mjs <refA> [refB]");
  process.exit(2);
}

function load(ref) {
  if (!ref) {
    return readdirSync(DIR)
      .filter((f) => f.endsWith(".css"))
      .map((f) => [f, readFileSync(join(DIR, f), "utf8")]);
  }
  const names = execFileSync("git", ["ls-tree", "--name-only", `${ref}:${DIR}`], { encoding: "utf8" })
    .split("\n")
    .filter((f) => f.endsWith(".css"));
  return names.map((f) => [f, execFileSync("git", ["show", `${ref}:${DIR}/${f}`], { encoding: "utf8", maxBuffer: 1 << 26 })]);
}

// Parser mínimo: blocos aninhados (@media/@supports/@container) e regras.
function parse(css, file, out) {
  css = css.replace(/\/\*[\s\S]*?\*\//g, "");
  let i = 0;
  function block(ctx) {
    while (i < css.length) {
      const open = css.indexOf("{", i);
      const close = css.indexOf("}", i);
      if (close !== -1 && (open === -1 || close < open)) {
        i = close + 1;
        return;
      }
      if (open === -1) return;
      const head = css.slice(i, open).trim().replace(/\s+/g, " ");
      i = open + 1;
      if (head.startsWith("@keyframes") || head.startsWith("@-webkit-keyframes") || head.startsWith("@font-face")) {
        const start = i;
        let depth = 1;
        while (depth && i < css.length) {
          if (css[i] === "{") depth++;
          else if (css[i] === "}") depth--;
          i++;
        }
        out.push({ file, ctx, sel: head, body: css.slice(start, i - 1), raw: true });
        continue;
      }
      if (head.startsWith("@")) {
        block([...ctx, head]);
        continue;
      }
      const end = css.indexOf("}", i);
      const body = css.slice(i, end);
      i = end + 1;
      out.push({ file, ctx, sel: head, body });
    }
  }
  block([]);
}

function decls(body) {
  const res = [];
  let depth = 0, cur = "";
  for (const ch of body) {
    if (ch === "(") depth++;
    if (ch === ")") depth--;
    if (ch === ";" && depth === 0) {
      res.push(cur);
      cur = "";
    } else cur += ch;
  }
  res.push(cur);
  return res
    .map((d) => d.trim())
    .filter(Boolean)
    .map((d) => {
      const k = d.indexOf(":");
      return [d.slice(0, k).trim().toLowerCase(), d.slice(k + 1).trim()];
    });
}

const norm = (v) =>
  v
    .replace(/\s+/g, " ")
    .replace(/\s*([,()/])\s*/g, "$1")
    .replace(/#[0-9a-f]{3,8}\b/gi, (h) => h.toLowerCase())
    .replace(/(^|[^\d.])0+\.(\d)/g, "$1.$2")
    .replace(/(\.\d*?)0+\b/g, "$1")
    .trim();

function themeOf(rule) {
  const s = rule.sel.replace(/\s/g, "");
  const media = rule.ctx.join(" ");
  if (s === ":root" && !rule.ctx.length) return "dark";
  let m = s.match(/^:root\[data-theme="?(\w+)"?\]$/);
  if (m && !rule.ctx.length) return m[1];
  if (/prefers-color-scheme:\s*light/.test(media) && /^:root/.test(s) && !s.includes(" ")) return "auto-light";
  return null;
}

function analyse(files) {
  const rules = [];
  for (const [f, css] of files) parse(css, f, rules);
  const themes = { dark: {} };
  for (const r of rules) {
    const t = themeOf(r);
    if (!t || r.raw) continue;
    themes[t] ??= {};
    for (const [k, v] of decls(r.body)) if (k.startsWith("--")) themes[t][k] = v;
  }
  const envs = {};
  for (const t of Object.keys(themes)) envs[t] = t === "dark" ? themes.dark : { ...themes.dark, ...themes[t] };
  const resolve = (v, env, depth = 0) =>
    depth > 20
      ? v
      : v.replace(/var\(\s*(--[\w-]+)\s*(?:,([^()]*(?:\([^()]*\))*[^()]*))?\)/g, (all, name, fb) => {
          if (name in env) return resolve(env[name], env, depth + 1);
          return fb !== undefined ? `var(${name},${resolve(fb, env, depth + 1)})` : all;
        });
  const entries = [];
  const themeNames = Object.keys(envs).sort();
  for (const r of rules) {
    if (themeOf(r)) continue; // definição de tokens: o efeito aparece no valor resolvido
    const ctx = r.ctx.map(norm).join(" & ");
    if (r.raw) {
      const v = themeNames.map((t) => norm(resolve(r.body, envs[t]))).join(" | ");
      entries.push(`${ctx} ${r.sel} :: ${v}`);
      continue;
    }
    const sels = r.sel.split(",").map((s) => s.replace(/\s+/g, " ").trim());
    for (const [k, v] of decls(r.body)) {
      const vals = themeNames.map((t) => norm(resolve(v, envs[t])));
      const val = vals.every((x) => x === vals[0]) ? vals[0] : themeNames.map((t, i) => `${t}=${vals[i]}`).join(" | ");
      for (const s of sels) entries.push(`${ctx}${ctx ? " " : ""}${s} { ${k}: ${val} }`);
    }
  }
  return { entries, themeNames };
}

const A = analyse(load(refA));
const B = analyse(load(refB));
const count = (list) => list.reduce((m, e) => m.set(e, (m.get(e) || 0) + 1), new Map());
const ca = count(A.entries), cb = count(B.entries);
const removed = [], added = [];
for (const [e, n] of ca) for (let k = (cb.get(e) || 0); k < n; k++) removed.push(e);
for (const [e, n] of cb) for (let k = (ca.get(e) || 0); k < n; k++) added.push(e);
if (asJson) console.log(JSON.stringify({ removed, added, themes: [A.themeNames, B.themeNames] }, null, 1));
else {
  for (const e of removed) console.log("- " + e);
  for (const e of added) console.log("+ " + e);
  console.log(`\n${A.entries.length} declarações em A, ${B.entries.length} em B; ${removed.length} removidas, ${added.length} adicionadas. Temas: ${B.themeNames.join(", ")}`);
}
process.exit(removed.length || added.length ? 1 : 0);
