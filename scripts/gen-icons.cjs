// Gera crates/yimusic-ui/src/icons.rs com o miolo SVG dos ícones lucide usados pelo app React.
// Uso: node gen-icons.cjs <react-dir> <out.rs> <Nome1> <Nome2> ...
const { createRequire } = require("node:module");
const fs = require("node:fs");
const path = require("node:path");

const [reactDir, out, ...names] = process.argv.slice(2);
const req = createRequire(path.join(reactDir, "package.json"));
const React = req("react");
const { renderToStaticMarkup } = req("react-dom/server");
const lucide = req("lucide-react");

const snake = (n) => n.replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/([A-Z])([A-Z][a-z])/g, "$1_$2").toUpperCase();
const lines = [
  "//! Ícones lucide (ISC) gerados do pacote `lucide-react` do app antigo. Não editar à mão:",
  "//! regenerar com o script de geração. Cada constante é o miolo do `<svg viewBox=\"0 0 24 24\">`.",
  "",
  "// Conjunto completo do app antigo: várias constantes só passam a ser usadas nas fases seguintes",
  "#![allow(dead_code)]",
  "",
  "use dioxus::prelude::*;",
  ""
];
const seen = new Set();
for (const name of names) {
  const Comp = lucide[name];
  if (!Comp || typeof Comp !== "object") continue;
  const markup = renderToStaticMarkup(React.createElement(Comp));
  const inner = markup.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
  const id = snake(name);
  if (seen.has(id)) continue;
  seen.add(id);
  lines.push(`pub const ${id}: &str = ${JSON.stringify(inner)};`);
}
lines.push(
  "",
  "/// Ícone SVG no mesmo formato do `lucide-react` (classe `lucide`, traço em `currentColor`).",
  "#[component]",
  "pub fn Icon(",
  "    svg: &'static str,",
  "    #[props(default = 24)] size: u32,",
  "    #[props(default = \"none\")] fill: &'static str,",
  "    #[props(default = 2.0)] stroke_width: f64,",
  "    #[props(default)] class: String,",
  ") -> Element {",
  "    rsx! {",
  "        svg {",
  "            xmlns: \"http://www.w3.org/2000/svg\",",
  "            width: \"{size}\",",
  "            height: \"{size}\",",
  "            view_box: \"0 0 24 24\",",
  "            fill,",
  "            stroke: \"currentColor\",",
  "            stroke_width: \"{stroke_width}\",",
  "            stroke_linecap: \"round\",",
  "            stroke_linejoin: \"round\",",
  "            class: \"lucide {class}\",",
  "            \"aria-hidden\": \"true\",",
  "            dangerous_inner_html: svg,",
  "        }",
  "    }",
  "}",
  ""
);
fs.writeFileSync(out, lines.join("\n"));
console.log(`${seen.size} ícones`);
