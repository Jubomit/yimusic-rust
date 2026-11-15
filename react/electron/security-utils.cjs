// Utilitários de segurança PUROS (sem dependência do Electron) — testáveis com `node --test`.
// Validação de payloads IPC, redação de segredos em logs, limitador de taxa e allowlists de host.

// ==========================================
// Validação de payloads IPC
// ==========================================
const VIDEO_ID_RE = /^[\w-]{11}$/;
const BROWSE_ID_RE = /^[\w-]{2,64}$/;

const isVideoId = (v) => typeof v === "string" && VIDEO_ID_RE.test(v);
const isBrowseId = (v) => typeof v === "string" && BROWSE_ID_RE.test(v);
// Id de canal/artista do YouTube Music (UC + 22 caracteres)
const isChannelId = (v) => typeof v === "string" && /^UC[\w-]{22}$/.test(v);
// Id de uma cópia dentro da playlist (playlistSetVideoId, ex. "56B44F6D10557CC6")
const isSetVideoId = (v) => typeof v === "string" && /^[\w-]{1,64}$/.test(v);

// Texto curto sem caracteres de controle; vazio se não for string
function cleanText(v, max = 200) {
  if (typeof v !== "string") return "";
  // Corta antes da regex: string gigante vinda do renderer não trava o main
  // eslint-disable-next-line no-control-regex
  return v.slice(0, max * 4).replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, max);
}

const EQ_BANDS = 5;
const EQ_LIMIT_DB = 24;

// Retorna 5 ganhos em dB (−24..24) ou null se o formato for inválido
function sanitizeEq(gains) {
  if (!Array.isArray(gains) || gains.length !== EQ_BANDS) return null;
  const out = [];
  for (const g of gains) {
    if (typeof g !== "number" || !Number.isFinite(g)) return null;
    out.push(Math.max(-EQ_LIMIT_DB, Math.min(EQ_LIMIT_DB, g)));
  }
  return out;
}

const PREAMP_LIMIT_DB = 12;

// Pré-amplificação em dB (-12..12) ou null
function sanitizePreamp(v) {
  if (typeof v !== "number" || !Number.isFinite(v)) return null;
  return Math.max(-PREAMP_LIMIT_DB, Math.min(PREAMP_LIMIT_DB, v));
}

// Volume 0..1 ou null
function sanitizeVolume(v) {
  if (typeof v !== "number" || !Number.isFinite(v)) return null;
  return Math.max(0, Math.min(1, v));
}

// Posição em segundos (0..24 h) ou null
function sanitizeSeek(v) {
  if (typeof v !== "number" || !Number.isFinite(v) || v < 0) return null;
  return Math.min(v, 24 * 3600);
}

// ==========================================
// Redação de segredos (logs)
// ==========================================
const SENSITIVE_COOKIE_NAMES =
  "SAPISID|APISID|SSID|HSID|SIDCC|SID|OSID|LSID|NID|LOGIN_INFO|__Secure-[13]PAPISID|__Secure-[13]PSID(?:CC|TS|RTS)?|__Secure-[13]PSIDTS|__Secure-[13]PSIDCC|__Secure-[13]PSIDRTS|__Secure-ENID|__Secure-YEC|__Host-[\\w-]+|VISITOR_INFO1_LIVE|VISITOR_PRIVACY_METADATA|YSC|PREF|SOCS|__Secure-ROLLOUT_TOKEN|ROLLOUT_TOKEN";
const SENSITIVE_KEYS =
  "access_token|accessToken|refresh_token|refreshToken|id_token|idToken|token|authorization|password|passwd|secret|api[_-]?key|key|sig|signature|lsig|pot|cookie|client_secret";

// Prefixo opcional de chave composta (session_token, x-foo-key). `\b` não serve: `_` é caractere de
// palavra, então não há fronteira entre `session_` e `token` e o segredo vazava nos logs.
// Limitado a 40: com `[\w-]*` sequências longas de `-`/`_` custavam O(n²).
const KEY_PREFIX = "(?:[\\w-]{0,40}[_-])?";

const REDACTIONS = [
  // Cabeçalhos
  [/(\b(?:authorization|cookie|set-cookie|x-goog-[\w-]{1,64}|x-youtube-[\w-]{1,64})\s*[:=]\s*)[^\r\n]+/gi, "$1[REDACTED]"],
  // Cabeçalhos despejados em JSON (ex.: HttpError do electron-updater): "set-cookie": [...] / "cookie": "..."
  [/("(?:set-cookie|cookie|authorization|proxy-authorization|x-goog-[\w-]{1,64}|x-youtube-[\w-]{1,64})"\s*:\s*)(\[[^\]]*\]|"[^"]*")/gi, '$1"[REDACTED]"'],
  [/\b(SAPISIDHASH|SAPISID1PHASH|SAPISID3PHASH)\s+[\w-]+/gi, "$1 [REDACTED]"],
  [/\b(Bearer|Basic)\s+[\w.~+/=-]{8,}/gi, "$1 [REDACTED]"],
  // Cookies conhecidos: NOME=valor
  [new RegExp(`\\b(${SENSITIVE_COOKIE_NAMES})=[^;\\s"',}]+`, "gi"), "$1=[REDACTED]"],
  // JSON / pares chave: valor
  [new RegExp(`("${KEY_PREFIX}(?:${SENSITIVE_KEYS})"\\s*:\\s*)"[^"]*"`, "gi"), '$1"[REDACTED]"'],
  [new RegExp(`(?<![A-Za-z0-9])(${KEY_PREFIX}(?:${SENSITIVE_KEYS})=)[^&\\s"',;]+`, "gi"), "$1[REDACTED]"],
  // Tokens com formato conhecido (Google OAuth access/refresh)
  [/\bya29\.[\w-]{10,}/g, "[REDACTED]"],
  [/\b1\/\/[\w-]{20,}/g, "[REDACTED]"],
  // Query string de qualquer URL (pode carregar assinatura/token)
  // (host+caminho limitado: sem teto o regex era quadrático em textos com muitos "http://" seguidos)
  [/(https?:\/\/[^\s?#"'<>]{1,1024})\?[^\s"'<>]*/gi, "$1?[REDACTED]"]
];

const SENSITIVE_KEY_RE = new RegExp(`^${KEY_PREFIX}(?:${SENSITIVE_KEYS})$`, "i");

// Teto de entrada: as regex rodam no processo principal e um log não precisa de mais que isso
const REDACT_MAX_CHARS = 64 * 1024;

function redactSecrets(input) {
  if (input == null) return input;
  let text = typeof input === "string" ? input : String(input);
  if (text.length > REDACT_MAX_CHARS) text = `${text.slice(0, REDACT_MAX_CHARS)}…[truncado]`;
  for (const [re, repl] of REDACTIONS) text = text.replace(re, repl);
  return text;
}

// Redige recursivamente strings dentro de um objeto (para o campo `extra` dos logs)
function redactDeep(value, depth = 0) {
  if (value == null) return value;
  // Fundo demais: não devolve o valor cru (poderia carregar segredo) nem segue referência circular
  if (depth > 6) return "[truncated]";
  if (typeof value === "string") return redactSecrets(value);
  if (Array.isArray(value)) return value.map((v) => redactDeep(v, depth + 1));
  if (typeof value === "object") {
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      out[k] = SENSITIVE_KEY_RE.test(k) ? "[REDACTED]" : redactDeep(v, depth + 1);
    }
    return out;
  }
  return value;
}

// ==========================================
// Limitador de taxa (janela deslizante)
// ==========================================
function createRateLimiter({ max, windowMs, now = Date.now }) {
  const hits = [];
  return function allow() {
    const t = now();
    while (hits.length && t - hits[0] > windowMs) hits.shift();
    if (hits.length >= max) return false;
    hits.push(t);
    return true;
  };
}

// ==========================================
// Hosts
// ==========================================
// Player oculto: só o que o YouTube Music precisa para tocar (sem google.com genérico)
const PLAYER_HOSTS = new Set([
  "music.youtube.com",
  "www.youtube.com",
  "youtube.com",
  "accounts.youtube.com",
  "consent.youtube.com",
  "accounts.google.com"
]);

function isPlayerHost(url) {
  try {
    const u = new URL(url);
    return u.protocol === "https:" && PLAYER_HOSTS.has(u.hostname.toLowerCase());
  } catch {
    return false;
  }
}

// Abrir no navegador do sistema: hostnames exatos (nada de sites.google.com, docs.google.com etc.,
// que hospedam conteúdo de terceiros) e sem redirecionadores do google.com (/url?q=, /amp, /translate)
const EXTERNAL_HOSTS = new Set([
  "google.com",
  "www.google.com",
  "accounts.google.com",
  "myaccount.google.com",
  "support.google.com",
  "youtube.com",
  "www.youtube.com",
  "m.youtube.com",
  "music.youtube.com"
]);
const GOOGLE_REDIRECT_PATH_RE = /^\/(?:url|amp|translate|search)(?:\/|$)/i;
// Redirecionadores do YouTube (/redirect?q=<url>, /attribution_link?u=<url>) abrem sites de terceiros
const YOUTUBE_REDIRECT_PATH_RE = /^\/(?:redirect|attribution_link)(?:\/|$)/i;

function isExternalOpenAllowed(url) {
  try {
    const u = new URL(url);
    if (u.protocol !== "https:" || u.username || u.password) return false;
    const host = u.hostname.toLowerCase();
    if (!EXTERNAL_HOSTS.has(host)) return false;
    // Decodifica antes de testar: "/%72edirect" é "/redirect" para o servidor
    let pathname;
    try {
      // Barras repetidas também: o servidor redireciona "//url" e "/%2F%2Fredirect" para o redirecionador
      pathname = decodeURIComponent(u.pathname).replace(/\/{2,}/g, "/");
    } catch {
      return false;
    }
    if (host.endsWith("google.com") && GOOGLE_REDIRECT_PATH_RE.test(pathname)) return false;
    if (YOUTUBE_REDIRECT_PATH_RE.test(pathname)) return false;
    return true;
  } catch {
    return false;
  }
}

// Navegação da janela de login: Google/YouTube/gstatic (qualquer subdomínio, o login usa vários),
// exceto subdomínios que servem conteúdo de terceiros
const LOGIN_NAV_HOST_RE = /^(?:[a-z0-9-]+\.)*(?:google\.com|google\.com\.br|youtube\.com|gstatic\.com)$/i;
// Em qualquer posição: "evil.script.google.com" também serve conteúdo de terceiros
const USER_CONTENT_HOST_RE = /(?:^|\.)(?:sites|script|docs|drive|translate|groups|blogger|storage|firebase|appspot)\./i;

function isLoginNavHost(url) {
  try {
    const u = new URL(url);
    if (u.protocol !== "https:") return false;
    const host = u.hostname.toLowerCase();
    return LOGIN_NAV_HOST_RE.test(host) && !USER_CONTENT_HOST_RE.test(host);
  } catch {
    return false;
  }
}

// Capas: só CDNs de imagem do Google/YouTube, https, sem credenciais nem porta (usado pelo extrator de cor)
const COVER_HOST_RE = /^(?:(?:lh\d|yt\d)\.(?:googleusercontent|ggpht)\.com|i\d?\.ytimg\.com)$/i;

function isCoverUrl(url) {
  if (typeof url !== "string" || url.length > 2048) return false;
  try {
    const u = new URL(url);
    return u.protocol === "https:" && !u.username && !u.password && !u.port && COVER_HOST_RE.test(u.hostname);
  } catch {
    return false;
  }
}

// ==========================================
// Cookies da sessão (cópia para o player)
// ==========================================
const COOKIE_NAME_RE = /^[\w.!#$%&'*+^`|~-]{1,128}$/;
const COOKIE_VALUE_RE = /^[\x21\x23-\x2b\x2d-\x3a\x3c-\x5b\x5d-\x7e]{0,4096}$/;

// Cookies de sessão que o Google marca HttpOnly na origem. Ao recopiar a sessão em partições que
// carregam conteúdo remoto (player/downloads), esses nomes precisam voltar HttpOnly — sem a flag,
// um script na página lê a cadeia de sessão via document.cookie (auditoria run-1,
// player.cookie-copy-drops-httponly). SAPISID/APISID ficam de fora de propósito: o JS do YouTube
// precisa lê-los para montar o cabeçalho SAPISIDHASH. Variantes __Secure-*PSIDTS ficam de fora
// também: são reescritas pelo próprio JS do Google (document.cookie) e HttpOnly as quebraria.
const HTTPONLY_COOKIE_RE =
  /^(?:SID|HSID|SSID|SIDCC|__Secure-[13]PSID|__Secure-[13]PSIDCC)$/;

function isHttpOnlyCookieName(name) {
  return typeof name === "string" && HTTPONLY_COOKIE_RE.test(name);
}

// Divide "a=b; c=d" em pares válidos; descarta nomes/valores malformados (injeção de atributos)
function parseCookieString(cookie) {
  const out = [];
  if (typeof cookie !== "string") return out;
  for (const part of cookie.split(/;\s*/)) {
    const eq = part.indexOf("=");
    if (eq <= 0) continue;
    const name = part.slice(0, eq);
    const value = part.slice(eq + 1);
    if (!COOKIE_NAME_RE.test(name) || !COOKIE_VALUE_RE.test(value)) continue;
    out.push({ name, value });
    if (out.length >= 80) break;
  }
  return out;
}

// Aceita o cabeçalho "Cookie: ..." (copiado do DevTools) ou só a linha de cookies.
// Devolve a linha normalizada, sem quebras de linha, pronta para parseCookieString.
function parseCookieHeader(input) {
  if (typeof input !== "string") return "";
  // Pega a linha "Cookie:" (inclusive continuação indentada) em um bloco de cabeçalhos; senão usa a entrada crua
  const match = /(?:^|\n)[ \t]*cookie:[ \t]*([^\n]*(?:\n[ \t]+[^\n]*)*)/i.exec(input);
  return (match ? match[1] : input).replace(/\s*\n\s*/g, " ").replace(/\r/g, "").trim();
}

// Cookies que o Google reescreve sozinho com a sessão em uso (rotação). A página do player rotaciona na
// partição em memória; se o cofre guardar o valor antigo, o Google invalida a sessão ("expira rápido").
const ROTATING_COOKIE_RE = /^(?:__Secure-[13]PSID(?:TS|CC)|SIDCC)$/;

function isRotatingCookieName(name) {
  return typeof name === "string" && ROTATING_COOKIE_RE.test(name);
}

// Aplica à cadeia de cookies do cofre os valores rotacionados ({name, value}). Só atualiza nomes que já
// existem na sessão ou que são de rotação conhecidos; nome/valor malformado é descartado. Devolve a
// cadeia nova, ou `null` se nada mudou (nada a gravar).
function applyRotatedCookies(cookie, rotated) {
  if (typeof cookie !== "string" || !cookie || !Array.isArray(rotated)) return null;
  const pairs = parseCookieString(cookie);
  if (!pairs.length) return null;
  let changed = false;
  for (const r of rotated) {
    if (!r || !isRotatingCookieName(r.name) || !COOKIE_VALUE_RE.test(String(r.value ?? "")) || !r.value) continue;
    const hit = pairs.find((p) => p.name === r.name);
    if (hit) {
      if (hit.value !== r.value) {
        hit.value = r.value;
        changed = true;
      }
    } else if (pairs.length < 80) {
      pairs.push({ name: r.name, value: r.value });
      changed = true;
    }
  }
  return changed ? pairs.map((p) => `${p.name}=${p.value}`).join("; ") : null;
}

const NETWORK_ERROR_RE =/(fetch failed|ENOTFOUND|ETIMEDOUT|ECONNRESET|ECONNREFUSED|EAI_AGAIN|ENETUNREACH|ERR_INTERNET_DISCONNECTED|ERR_NETWORK_CHANGED|ERR_NAME_NOT_RESOLVED|ERR_CONNECTION_\w+|ERR_TIMED_OUT|socket hang up|network)/i;
// Só sinais inequívocos de sessão inválida. 403 NÃO entra: o YouTube devolve 403 por rate limit,
// verificação de bot e restrição regional sem a sessão ter sido revogada (e "revoked" apaga o cofre).
// "unauthorized" sozinho também não entra: aparece em 403 e derrubava conta válida.
const AUTH_ERROR_RE = /(status code 401|must be signed in|not logged in|login required|unauthenticated)/i;

// Classifica a falha para diferenciar "sem internet" de "sessão revogada pelo Google"
function classifyInnertubeError(err) {
  const text = `${err?.message || ""} ${err?.code || ""} ${err?.cause?.code || ""} ${err?.cause?.message || ""}`;
  if (NETWORK_ERROR_RE.test(text)) return "offline";
  if (AUTH_ERROR_RE.test(text)) return "revoked";
  return "error";
}

// [FEATURE:DOWNLOADS] INÍCIO
const HEX_COLOR_RE = /^#[0-9a-f]{6}$/i;

// Aceita apenas URLs do protocolo interno local (yimusic-media://local/...) sem credenciais nem traversal
function isLocalMediaUrl(url) {
  if (typeof url !== "string" || url.length > 256) return false;
  try {
    const u = new URL(url);
    if (u.protocol !== "yimusic-media:" || u.hostname !== "local" || u.username || u.password || u.port) return false;
    if (u.pathname.includes("..") || u.pathname.includes("\\")) return false;
    if (u.pathname === "/player") return isVideoId(u.searchParams.get("v") || "");
    const m = /^\/(?:audio|cover)\/([\w-]{11})$/.exec(u.pathname);
    return Boolean(m && isVideoId(m[1]));
  } catch {
    return false;
  }
}

// Sanitiza metadados de uma faixa vindos do renderer antes de enfileirar download ou persistir em index.json
function sanitizeDownloadTrack(raw) {
  if (!raw || typeof raw !== "object" || !isVideoId(raw.id)) return null;
  const title = cleanText(raw.title, 200) || "Sem título";
  const artist = cleanText(raw.artist, 200) || "Artista desconhecido";
  const album = cleanText(raw.album, 200);
  const durNum = Number(raw.duration);
  const duration = Number.isFinite(durNum) && durNum > 0 ? Math.min(Math.round(durNum), 24 * 3600) : 0;
  const cover = isCoverUrl(raw.cover) ? raw.cover : "";
  const color = typeof raw.color === "string" && HEX_COLOR_RE.test(raw.color) ? raw.color.toLowerCase() : "";
  const secondaryColor =
    typeof raw.secondaryColor === "string" && HEX_COLOR_RE.test(raw.secondaryColor) ? raw.secondaryColor.toLowerCase() : "";
  const artists = Array.isArray(raw.artists)
    ? raw.artists
        .slice(0, 10)
        .map((a) => ({
          name: cleanText(a?.name, 120),
          id: isChannelId(a?.id) ? a.id : ""
        }))
        .filter((a) => a.name)
    : [];
  return { id: raw.id, title, artist, artists, album, duration, cover, color, secondaryColor };
}
// [FEATURE:DOWNLOADS] FIM

module.exports = {
  isRotatingCookieName,
  applyRotatedCookies,
  classifyInnertubeError,
  isVideoId,
  isBrowseId,
  isChannelId,
  isSetVideoId,
  cleanText,
  sanitizeEq,
  sanitizePreamp,
  sanitizeVolume,
  sanitizeSeek,
  redactSecrets,
  redactDeep,
  createRateLimiter,
  isPlayerHost,
  isExternalOpenAllowed,
  isLoginNavHost,
  isCoverUrl,
  parseCookieString,
  parseCookieHeader,
  isHttpOnlyCookieName,
  // [FEATURE:DOWNLOADS] INÍCIO
  isLocalMediaUrl,
  sanitizeDownloadTrack
  // [FEATURE:DOWNLOADS] FIM
};
