import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const BUDGET = join(ROOT, "scripts/compliance-budget.json");
const args = new Set(process.argv.slice(2));

const PATTERNS = {
  "api-privada": /youtubei\/v1/g,
  "auth-por-cookie": /SAPISIDHASH/g,
  "leitura-de-cookies": /Network\.getAllCookies/g,
  "cookies-em-webview": /CreateCookie\(/g,
  "captura-de-stream": /googlevideo\.com|streamingData/g,
  "pular-anuncio": /ytp-(?:skip-)?ad-skip|ytp-skip-ad/g,
  "pular-anuncio-sozinho": /skipButton\(\)\??\.click|skip\.click\(/g,
  "audio-injetado": /createMediaElementSource|createBiquadFilter/g,
  "janela-oculta": /\.visible\(show\)|\.visible\(false\)/g,
  "codigo-oauth-a-terceiro": /"codeVerifier"/g,
  "logout-por-cookie": /accounts\.google\.com\/Logout/gi,
};
const EXEMPT = new Set(["crates/yimusic-core/src/containment.rs", "crates/yimusic-core/src/logging.rs"]);
const ALLOWED = new Set(["src-tauri/src/lib.rs janela-oculta"]);

const read = (path) => readFileSync(join(ROOT, path), "utf8");
const tracked = execFileSync(
  "git",
  ["ls-files", "--cached", "--others", "--exclude-standard", "--", "crates", "src-tauri"],
  { cwd: ROOT, encoding: "utf8" },
)
  .split("\n")
  .filter((f) => /\.(rs|js|mjs|html|json|toml)$/.test(f) && !EXEMPT.has(f) && existsSync(join(ROOT, f)));

const counts = {};
for (const file of tracked) {
  const text = read(file);
  for (const [name, re] of Object.entries(PATTERNS)) {
    const n = (text.match(re) ?? []).length;
    if (n && !(ALLOWED.has(`${file} ${name}`) && n === 1)) (counts[file] ??= {})[name] = n;
  }
}

if (args.has("--write")) {
  writeFileSync(BUDGET, `${JSON.stringify(counts, null, 2)}\n`);
  console.log("compliance-guard: orçamento gravado");
  process.exit(0);
}

const problems = [];
const budget = JSON.parse(readFileSync(BUDGET, "utf8"));
for (const [file, found] of Object.entries(counts)) {
  for (const [name, n] of Object.entries(found)) {
    const max = budget[file]?.[name] ?? 0;
    if (n > max) problems.push(`${file}: ${name} subiu de ${max} para ${n}`);
  }
}

const switches = read("crates/yimusic-types/src/containment.rs");
for (const [key, value] of [["YOUTUBE_PRIVATE_ENABLED", "true"], ["YOUTUBE_DOWNLOADS_ENABLED", 'cfg!(target_os = "android")'], ["SYNC_ENABLED", 'cfg!(target_os = "android")']]) {
  if (!switches.includes(`pub const ${key}: bool = ${value};`)) problems.push(`${key} deve ser ${value}`);
}

const GATES = [
  ["crates/yimusic-core/src/innertube/client.rs", "ytcfg", "ensure_allowed("],
  ["crates/yimusic-core/src/innertube/client.rs", "send", "ensure_allowed("],
  ["crates/yimusic-core/src/innertube/client.rs", "ensure_allowed", "containment::url_allowed("],
  ["crates/yimusic-core/src/service.rs", "revoke_remote", "containment::url_allowed("],
  ["crates/yimusic-core/src/downloads.rs", "download_audio", "containment::url_allowed("],
  ["crates/yimusic-core/src/sync.rs", "login_google", "containment::sync()?"],
  ["src-tauri/src/ytm_commands.rs", "guard", "containment::youtube()?"],
  ["src-tauri/src/auth.rs", "auth_get_account", "containment::youtube()?"],
  ["src-tauri/src/auth.rs", "auth_sync_library", "containment::youtube()?"],
  ["src-tauri/src/auth.rs", "auth_import_cookie", "containment::youtube()?"],
  ["src-tauri/src/auth.rs", "auth_browser_login", "containment::youtube()?"],
  ["src-tauri/src/auth.rs", "auth_resume", "containment::youtube()?"],
  ["src-tauri/src/player.rs", "song", "is_local_id("],
  ["src-tauri/src/downloads.rs", "ensure_worker", "containment::downloads()"],
  ["src-tauri/src/downloads.rs", "downloads_add", "containment::downloads()?"],
  ["src-tauri/src/downloads.rs", "downloads_export_lyrics", "containment::youtube()?"],
  ["src-tauri/src/downloads.rs", "start", "containment::YOUTUBE_DOWNLOADS_ENABLED"],
  ["src-tauri/src/sync_commands.rs", "sync_set_url", "containment::sync()?"],
  ["src-tauri/src/sync_commands.rs", "sync_login_google", "containment::sync()?"],
  ["src-tauri/src/sync_commands.rs", "sync_login_password", "containment::sync()?"],
  ["src-tauri/src/sync_commands.rs", "sync_register", "containment::sync()?"],
  ["src-tauri/src/sync_commands.rs", "sync_now", "containment::sync()?"],
];
for (const [file, fn, gate] of GATES) {
  if (!existsSync(join(ROOT, file))) continue;
  const text = read(file);
  const start = text.search(new RegExp(`\\bfn ${fn}\\b`));
  if (start < 0) continue;
  const rest = text.slice(start + 3);
  const end = rest.search(/\n\s*(?:pub(?:\([^)]*\))? )?(?:async )?fn /);
  if (!(end < 0 ? rest : rest.slice(0, end)).includes(gate)) problems.push(`${file}: ${fn} sem ${gate}`);
}

for (const file of tracked.filter((f) => f.startsWith("src-tauri/capabilities/"))) {
  const urls = JSON.parse(read(file)).remote?.urls ?? [];
  for (const url of urls) {
    if (/youtube/i.test(url) && !(file.endsWith("/player.json") && url === "https://music.youtube.com/*")) problems.push(`${file}: capability remota para ${url}`);
  }
}

if (args.has("--release")) {
  const left = Object.values(counts).flatMap(Object.values).reduce((a, b) => a + b, 0);
  if (left) problems.push(`release congelada: restam ${left} ocorrências de código proibido (Fases 3 e 4)`);
}

if (problems.length) {
  for (const p of problems) console.error(`compliance-guard: ${p}`);
  process.exit(1);
}
console.log("compliance-guard: ok");
