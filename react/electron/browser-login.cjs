// Login automático pelo navegador padrão (Chromium): abre uma janela real com perfil temporário,
// captura os cookies via Chrome DevTools Protocol e fecha tudo. Firefox não fala CDP.
const { execFile, execFileSync, spawn } = require("child_process");
const fs = require("fs");
const http = require("http");
const os = require("os");
const path = require("path");
const { parseCookieString } = require("./security-utils.cjs");

const CDP_POLL_MS = 1000;
const CDP_START_TIMEOUT_MS = 15000;
const PROFILE_PREFIX = "yimusic-browser-profile-";
const STRONG_COOKIE_NAMES = new Set(["SAPISID", "__Secure-3PAPISID"]);
// Nomes de executáveis que falam CDP (Chromium). Firefox/IE ficam de fora.
const CHROMIUM_EXE_NAMES = new Set([
  "chrome.exe",
  "msedge.exe",
  "opera.exe",
  "brave.exe",
  "vivaldi.exe",
  "chromium.exe",
  "arc.exe",
  "browser.exe",
  "whale.exe",
  "thorium.exe",
  "yandex.exe"
]);

function envPath(base, ...parts) {
  return base ? path.join(base, ...parts) : "";
}

// Navegadores Chromium conhecidos, em ordem de preferência para o fallback.
const KNOWN_BROWSERS = [
  {
    name: "Google Chrome",
    paths: [
      envPath(process.env.PROGRAMFILES, "Google", "Chrome", "Application", "chrome.exe"),
      envPath(process.env["PROGRAMFILES(X86)"], "Google", "Chrome", "Application", "chrome.exe"),
      envPath(process.env.LOCALAPPDATA, "Google", "Chrome", "Application", "chrome.exe")
    ]
  },
  {
    name: "Microsoft Edge",
    paths: [
      envPath(process.env["PROGRAMFILES(X86)"], "Microsoft", "Edge", "Application", "msedge.exe"),
      envPath(process.env.PROGRAMFILES, "Microsoft", "Edge", "Application", "msedge.exe")
    ]
  },
  {
    name: "Opera GX",
    paths: [
      envPath(process.env.LOCALAPPDATA, "Programs", "Opera GX", "opera.exe"),
      envPath(process.env.PROGRAMFILES, "Opera GX", "opera.exe"),
      envPath(process.env["PROGRAMFILES(X86)"], "Opera GX", "opera.exe")
    ]
  },
  {
    name: "Opera",
    paths: [
      envPath(process.env.LOCALAPPDATA, "Programs", "Opera", "opera.exe"),
      envPath(process.env.PROGRAMFILES, "Opera", "opera.exe"),
      envPath(process.env["PROGRAMFILES(X86)"], "Opera", "opera.exe")
    ]
  },
  {
    name: "Brave",
    paths: [
      envPath(process.env.PROGRAMFILES, "BraveSoftware", "Brave-Browser", "Application", "brave.exe"),
      envPath(process.env["PROGRAMFILES(X86)"], "BraveSoftware", "Brave-Browser", "Application", "brave.exe"),
      envPath(process.env.LOCALAPPDATA, "BraveSoftware", "Brave-Browser", "Application", "brave.exe")
    ]
  },
  {
    name: "Vivaldi",
    paths: [
      envPath(process.env.LOCALAPPDATA, "Vivaldi", "Application", "vivaldi.exe"),
      envPath(process.env.PROGRAMFILES, "Vivaldi", "Application", "vivaldi.exe")
    ]
  },
  {
    name: "Chromium",
    paths: [
      envPath(process.env.PROGRAMFILES, "Chromium", "Application", "chrome.exe"),
      envPath(process.env.LOCALAPPDATA, "Chromium", "Application", "chrome.exe")
    ]
  }
];

function browserNameFor(executable) {
  const base = path.basename(String(executable || "")).toLowerCase();
  const full = String(executable || "").toLowerCase();
  if (base === "chrome.exe") return full.includes("chromium") ? "Chromium" : "Google Chrome";
  if (base === "msedge.exe") return "Microsoft Edge";
  if (base === "opera.exe") return full.includes("opera gx") ? "Opera GX" : "Opera";
  if (base === "brave.exe") return "Brave";
  if (base === "vivaldi.exe") return "Vivaldi";
  if (base === "arc.exe") return "Arc";
  if (base === "browser.exe" || base === "yandex.exe") return "Yandex";
  if (base === "whale.exe") return "Naver Whale";
  if (base === "thorium.exe") return "Thorium";
  if (base === "firefox.exe") return "Firefox";
  return base.replace(/\.exe$/i, "") || "Navegador";
}

function isChromiumExecutable(executable) {
  return CHROMIUM_EXE_NAMES.has(path.basename(String(executable || "")).toLowerCase());
}

// Extrai o caminho do .exe do comando do registro (com ou sem aspas).
function parseBrowserCommand(command) {
  if (typeof command !== "string") return "";
  const trimmed = command.trim();
  if (!trimmed) return "";
  if (trimmed.startsWith('"')) {
    const end = trimmed.indexOf('"', 1);
    return end > 0 ? trimmed.slice(1, end) : "";
  }
  const match = /^(.+?\.exe)(?:\s|$)/i.exec(trimmed);
  if (match) return match[1].trim();
  return trimmed.split(/\s+/)[0];
}

function regQuery(args) {
  if (process.platform !== "win32") return "";
  try {
    return execFileSync("reg", args, { encoding: "utf8", windowsHide: true, timeout: 5000 });
  } catch {
    return "";
  }
}

// Navegador padrão do Windows (UserChoice → comando do ProgId).
function getDefaultBrowser() {
  const progOut = regQuery([
    "query",
    "HKCU\\Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice",
    "/v",
    "ProgId"
  ]);
  const progMatch = /ProgId\s+REG_SZ\s+(.+)/i.exec(progOut);
  if (!progMatch) return null;
  const progId = progMatch[1].trim();
  if (!progId) return null;
  const cmdOut = regQuery(["query", `HKCR\\${progId}\\shell\\open\\command`, "/ve"]);
  const cmdMatch = /REG_SZ\s+(.+)/i.exec(cmdOut);
  if (!cmdMatch) return null;
  const executable = parseBrowserCommand(cmdMatch[1].trim());
  if (!executable || !fs.existsSync(executable)) return null;
  return {
    name: browserNameFor(executable),
    executable,
    isChromium: isChromiumExecutable(executable)
  };
}

function detectInstalledBrowsers() {
  const found = [];
  const seen = new Set();
  for (const def of KNOWN_BROWSERS) {
    for (const candidate of def.paths) {
      if (!candidate || seen.has(candidate) || !fs.existsSync(candidate)) continue;
      seen.add(candidate);
      found.push({ name: def.name, executable: candidate, isChromium: true });
      break;
    }
  }
  return found;
}

// Prefere o navegador padrão; se ele não for Chromium (ex.: Firefox), usa o primeiro Chromium instalado.
function findChromiumBrowser() {
  const preferred = getDefaultBrowser();
  if (preferred?.isChromium) return preferred;
  return detectInstalledBrowsers()[0] || null;
}

function isUsableCookie(cookie) {
  if (!cookie || typeof cookie.name !== "string" || typeof cookie.value !== "string") return false;
  const domain = String(cookie.domain || "").toLowerCase().replace(/^\./, "");
  if (domain !== "youtube.com" && !domain.endsWith(".youtube.com")) return false;
  const cookiePath = String(cookie.path || "/");
  if (cookiePath !== "/" && cookiePath !== "") return false;
  if (typeof cookie.expires === "number" && cookie.expires > 0 && cookie.expires * 1000 <= Date.now()) return false;
  return true;
}

// Monta a mesma cadeia que a janela sandbox captura: só cookies do YouTube com path "/".
// Domínios mais específicos vêm primeiro; nomes repetidos ficam com o primeiro.
function buildCookieString(cookies) {
  if (!Array.isArray(cookies)) return "";
  const usable = cookies
    .filter(isUsableCookie)
    .sort((a, b) => String(b.domain || "").length - String(a.domain || "").length);
  const seen = new Set();
  const parts = [];
  for (const cookie of usable) {
    if (seen.has(cookie.name)) continue;
    seen.add(cookie.name);
    parts.push(`${cookie.name}=${cookie.value}`);
  }
  const parsed = parseCookieString(parts.join("; "));
  return parsed.map((p) => `${p.name}=${p.value}`).join("; ");
}

function hasStrongCookies(cookies) {
  return Array.isArray(cookies) && cookies.some((c) => isUsableCookie(c) && STRONG_COOKIE_NAMES.has(c.name));
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// Perfis temporários de execuções que morreram sem limpar (queda/crash) não podem acumular.
// Assíncrono: apagar um perfil de navegador são milhares de arquivos e travaria o main.
async function cleanupStaleProfiles(maxAgeMs = 60 * 60 * 1000) {
  try {
    const now = Date.now();
    for (const name of await fs.promises.readdir(os.tmpdir())) {
      if (!name.startsWith(PROFILE_PREFIX)) continue;
      const dir = path.join(os.tmpdir(), name);
      try {
        const stat = await fs.promises.stat(dir);
        if (now - stat.mtimeMs <= maxAgeMs) continue;
        await fs.promises.rm(dir, { recursive: true, force: true, maxRetries: 2, retryDelay: 100 });
      } catch {}
    }
  } catch {}
}

function httpGetJson(url) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, { timeout: 2000 }, (res) => {
      let body = "";
      res.setEncoding("utf8");
      res.on("data", (chunk) => {
        body += chunk;
      });
      res.on("end", () => {
        if (res.statusCode !== 200) {
          reject(new Error(`HTTP ${res.statusCode}`));
          return;
        }
        try {
          resolve(JSON.parse(body));
        } catch (err) {
          reject(err);
        }
      });
    });
    req.on("timeout", () => req.destroy(new Error("timeout")));
    req.on("error", reject);
  });
}

// O Chromium grava a porta escolhida em DevToolsActivePort quando usamos --remote-debugging-port=0.
async function waitForPort(profileDir, timeoutMs, isCancelled) {
  const file = path.join(profileDir, "DevToolsActivePort");
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (isCancelled()) return 0;
    try {
      const text = await fs.promises.readFile(file, "utf8");
      const port = Number(text.replace(/^\uFEFF/, "").split(/\r?\n/)[0].trim());
      if (Number.isInteger(port) && port > 0) return port;
    } catch {}
    await sleep(200);
  }
  return 0;
}

async function waitForJson(url, timeoutMs, isCancelled) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (isCancelled()) return null;
    try {
      return await httpGetJson(url);
    } catch {}
    await sleep(200);
  }
  return null;
}

function connectCdp(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map();
    let nextId = 1;
    let closed = false;
    const failPending = (err) => {
      for (const entry of pending.values()) entry.reject(err);
      pending.clear();
    };
    ws.onopen = () =>
      resolve({
        send(method, params = {}) {
          if (closed) return Promise.reject(new Error("Navegador fechado."));
          return new Promise((res, rej) => {
            const id = nextId++;
            pending.set(id, { resolve: res, reject: rej });
            try {
              ws.send(JSON.stringify({ id, method, params }));
            } catch (err) {
              pending.delete(id);
              rej(err);
            }
          });
        },
        close() {
          closed = true;
          try {
            ws.close();
          } catch {}
        },
        get closed() {
          return closed;
        }
      });
    ws.onmessage = (event) => {
      let msg;
      try {
        msg = JSON.parse(event.data);
      } catch {
        return;
      }
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.error) entry.reject(new Error(msg.error.message || "Falha no navegador."));
      else entry.resolve(msg.result);
    };
    ws.onerror = () => {
      if (!closed) {
        closed = true;
        reject(new Error("Falha ao conectar na depuração do navegador."));
      }
      failPending(new Error("Falha na conexão com o navegador."));
    };
    ws.onclose = () => {
      closed = true;
      failPending(new Error("Navegador fechado."));
    };
  });
}

async function getAllCookies(cdp) {
  try {
    const result = await cdp.send("Network.getAllCookies");
    return Array.isArray(result?.cookies) ? result.cookies : [];
  } catch {
    const result = await cdp.send("Storage.getCookies");
    return Array.isArray(result?.cookies) ? result.cookies : [];
  }
}

function killTree(child, alreadyExited = false) {
  if (alreadyExited || !child || child.exitCode !== null) return;
  try {
    execFile("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true }, () => {});
  } catch {}
}

function waitForExit(child, timeoutMs) {
  if (!child || !child.pid || child.exitCode !== null || child.signalCode !== null) return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(done, timeoutMs);
    child.once("exit", done);
    child.once("error", done);
  });
}

function launchBrowser({ executable, profileDir, loginUrl, remoteDebugging, headless }) {
  const args = [
    `--user-data-dir=${profileDir}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-sync",
    "--disable-extensions",
    "--disable-component-update",
    "--disable-session-crashed-bubble"
  ];
  if (headless) args.push("--headless=new");
  if (remoteDebugging) {
    args.push("--remote-debugging-port=0", "--remote-debugging-address=127.0.0.1", "--disable-background-networking");
  }
  args.push(loginUrl);
  return spawn(executable, args, { stdio: "ignore", windowsHide: false });
}

// Fecha a janela sem /F para o navegador gravar os cookies no perfil; o force kill fica de reserva.
function closeBrowser(child) {
  if (!child || child.exitCode !== null) return;
  try {
    execFile("taskkill", ["/PID", String(child.pid)], { windowsHide: true }, () => {});
  } catch {}
}

// Observa as janelas do processo do navegador que o app abriu (PID), via UI Automation.
// Pelo PID e não pelo título: uma aba "... - YouTube - Opera" do navegador do usuário era confundida
// com a janela do login e o app esperava para sempre. Título com "YouTube Music" = login concluído;
// todas as janelas do processo fecharam = cancelado. Um PowerShell só, sem CDP.
function watchLoginWindow({ pid, timeoutMs }) {
  const browserPid = Number(pid) > 0 ? Math.trunc(Number(pid)) : 0;
  const script = `
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$browserPid = ${browserPid}
$deadline = (Get-Date).AddMilliseconds(${timeoutMs})
$seen = $false
while ((Get-Date) -lt $deadline) {
  $children = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
  $mine = @($children | Where-Object { $_.Current.ProcessId -eq $browserPid -and $_.Current.NativeWindowHandle })
  if ($mine.Count -gt 0) {
    if (-not $seen) { $seen = $true; Write-Output "FOUND $($mine[0].Current.NativeWindowHandle)" }
    foreach ($c in $mine) {
      if ($c.Current.Name -like "*YouTube Music*") { Write-Output "LOGIN"; exit }
    }
  } elseif ($seen) { Write-Output "EXIT"; exit }
  Start-Sleep -Milliseconds 500
}
Write-Output "TIMEOUT"
`;
  const child = spawn("powershell", ["-NoProfile", "-WindowStyle", "Hidden", "-Command", script], {
    windowsHide: true,
    stdio: ["ignore", "pipe", "ignore"]
  });
  let settled = false;
  let resolvePromise;
  let targetHandle = 0;
  const promise = new Promise((resolve) => {
    resolvePromise = resolve;
  });
  let buffer = "";
  const finish = (result) => {
    if (settled) return;
    settled = true;
    clearTimeout(timer);
    try {
      child.kill();
    } catch {}
    resolvePromise(result);
  };
  const timer = setTimeout(() => finish("timeout"), timeoutMs + 5000);
  child.stdout.on("data", (chunk) => {
    buffer += chunk.toString();
    const found = /FOUND\s+(\d+)/.exec(buffer);
    if (found) targetHandle = Number(found[1]);
    if (buffer.includes("LOGIN")) finish("login");
    else if (buffer.includes("EXIT")) finish("exit");
    else if (buffer.includes("TIMEOUT")) finish("timeout");
  });
  child.on("error", () => finish("error"));
  child.on("exit", () => {
    if (!settled) finish(buffer.includes("LOGIN") ? "login" : "exit");
  });
  return {
    promise,
    cancel: (result = "cancelled") => finish(result),
    get handle() {
      return targetHandle;
    }
  };
}

/**
 * Duas fases para o Google não recusar o navegador:
 * 1. abre o navegador SEM CDP e espera o título "YouTube Music" (login concluído);
 * 2. fecha, reabre o MESMO perfil com CDP e lê os cookies.
 * Retorna { promise, cancel }.
 */
function captureCookies({ executable, loginUrl, timeoutMs = 10 * 60 * 1000, onProgress = () => {} }) {
  let cancelled = false;
  let child = null;
  let profileDir = null;
  let cdp = null;
  let childExited = false;
  let spawnError = null;
  let watcher = null;
  const isCancelled = () => cancelled || childExited;
  const cancel = () => {
    cancelled = true;
    try {
      cdp?.close();
    } catch {}
    watcher?.cancel("cancelled");
    killTree(child, childExited);
  };
  const promise = (async () => {
    try {
      await cleanupStaleProfiles();
      profileDir = fs.mkdtempSync(path.join(os.tmpdir(), PROFILE_PREFIX));
      // Fase 1: navegador normal, sem porta de depuração. O Google recusa o login quando o CDP está ativo.
      child = launchBrowser({ executable, profileDir, loginUrl, remoteDebugging: false });
      child.on("error", (err) => {
        spawnError = err;
        childExited = true;
        watcher?.cancel("error");
      });
      child.on("exit", () => {
        childExited = true;
        watcher?.cancel("exit");
      });
      if (!child.pid) {
        await new Promise((r) => setImmediate(r));
        return { error: spawnError?.message || "Falha ao abrir o navegador.", reason: "launch-failed" };
      }
      watcher = watchLoginWindow({ pid: child.pid, timeoutMs });
      if (cancelled) return { cancelled: true };
      const outcome = await watcher.promise;
      watcher = null;
      if (cancelled) return { cancelled: true };
      if (spawnError) return { error: spawnError.message || "Falha ao abrir o navegador.", reason: "launch-failed" };
      if (outcome === "cancelled" || outcome === "exit") return { cancelled: true };
      if (outcome === "timeout") return { error: "O login demorou demais e foi cancelado. Tente de novo.", reason: "timeout" };
      if (outcome === "error") return { error: "Não foi possível acompanhar a janela do navegador.", reason: "launch-failed" };

      onProgress("Login detectado! Capturando a sessão...");
      // Fase 2: fecha o navegador (taskkill sem /F envia WM_CLOSE para gravar cookies) e reabre com CDP.
      closeBrowser(child);
      await waitForExit(child, 3000);
      if (child.exitCode === null) killTree(child);
      await waitForExit(child, 3000);
      if (cancelled) return { cancelled: true };
      child = null;
      childExited = false;
      spawnError = null;
      try {
        fs.rmSync(path.join(profileDir, "DevToolsActivePort"), { force: true });
      } catch {}
      child = launchBrowser({ executable, profileDir, loginUrl: "about:blank", remoteDebugging: true, headless: true });
      child.on("error", (err) => {
        spawnError = err;
        childExited = true;
      });
      child.on("exit", () => {
        childExited = true;
      });
      const port = await waitForPort(profileDir, CDP_START_TIMEOUT_MS, isCancelled);
      if (spawnError) return { error: spawnError.message || "Falha ao abrir o navegador.", reason: "launch-failed" };
      if (cancelled || childExited) return { cancelled: true };
      if (!port) return { error: "O navegador não abriu a porta de depuração.", reason: "launch-failed" };
      const version = await waitForJson(`http://127.0.0.1:${port}/json/version`, CDP_START_TIMEOUT_MS, isCancelled);
      if (cancelled || childExited) return { cancelled: true };
      if (!version) return { error: "O navegador não respondeu à depuração.", reason: "launch-failed" };
      const targets = await waitForJson(`http://127.0.0.1:${port}/json`, CDP_START_TIMEOUT_MS, isCancelled);
      if (cancelled || childExited) return { cancelled: true };
      const page = Array.isArray(targets) ? targets.find((t) => t.type === "page") || targets[0] : null;
      if (!page?.webSocketDebuggerUrl) return { error: "Nenhuma aba do navegador encontrada.", reason: "launch-failed" };
      cdp = await connectCdp(page.webSocketDebuggerUrl);
      const readDeadline = Date.now() + 15000;
      while (Date.now() < readDeadline) {
        if (isCancelled()) return { cancelled: true };
        try {
          const cookies = await getAllCookies(cdp);
          if (hasStrongCookies(cookies)) {
            const cookieString = buildCookieString(cookies);
            if (cookieString && (cookieString.includes("SAPISID=") || cookieString.includes("__Secure-3PAPISID="))) {
              return { cookieString };
            }
          }
        } catch {
          if (isCancelled()) return { cancelled: true };
          // O perfil pode estar terminando de abrir; tenta de novo no próximo ciclo
        }
        await sleep(CDP_POLL_MS);
      }
      return { error: "Não encontrei a sessão do YouTube no navegador. Faça login e tente de novo.", reason: "no-cookies" };
    } catch (err) {
      if (cancelled || childExited) return { cancelled: true };
      return { error: err?.message || "Falha ao abrir o navegador.", reason: "launch-failed" };
    } finally {
      watcher?.cancel("cancelled");
      watcher = null;
      try {
        // Browser.close pode não responder: não deixa a promessa do login presa para sempre
        if (cdp && !cdp.closed) await Promise.race([cdp.send("Browser.close"), sleep(3000)]);
      } catch {}
      try {
        cdp?.close();
      } catch {}
      await waitForExit(child, 3000);
      killTree(child, childExited);
      await waitForExit(child, 3000);
      if (profileDir) {
        try {
          await fs.promises.rm(profileDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
        } catch (err) {
          console.warn("[BrowserLogin] Não foi possível apagar o perfil temporário:", err?.message);
        }
      }
    }
  })();
  return { promise, cancel };
}

module.exports = {
  buildCookieString,
  browserNameFor,
  captureCookies,
  detectInstalledBrowsers,
  findChromiumBrowser,
  getDefaultBrowser,
  hasStrongCookies,
  isChromiumExecutable,
  parseBrowserCommand,
  watchLoginWindow
};
