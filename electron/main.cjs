const { app, BrowserWindow, ipcMain, session, shell, Menu } = require("electron");
const path = require("path");
const fs = require("fs");
const { pathToFileURL } = require("url");
const {
  saveSecureSession,
  loadSecureSession,
  clearSecureSession,
  hasSecureSession,
  isEncryptionAvailable,
  looksLikeAuthenticatedSession,
  shredFile
} = require("./vault.cjs");
const ytmusic = require("./ytmusic.cjs");
const player = require("./player.cjs");
const { coverColors } = require("./cover-color.cjs");
const lock = require("./lock.cjs");
const { registerUpdater } = require("./updater.cjs");
const { PROD_CSP_HEADER, DEV_CSP } = require("./csp.cjs");
const {
  isVideoId,
  isBrowseId,
  cleanText,
  sanitizeEq,
  sanitizeVolume,
  sanitizeSeek,
  redactSecrets,
  redactDeep,
  createRateLimiter,
  isPlayerHost,
  isExternalOpenAllowed,
  isLoginNavHost,
  isCoverUrl
} = require("./security-utils.cjs");

ytmusic.init({
  sessionProvider: () => loadSecureSession(),
  // Letras sincronizadas vêm do LRCLIB (serviço externo): o usuário pode desligar
  allowExternalLyrics: () => lock.lyricsExternalEnabled()
});

// Diretório e arquivo persistente de Dev Error Logs
// Empacotado (asar) é somente leitura: usa userData
const LOGS_DIR = app.isPackaged
  ? path.join(app.getPath("userData"), "logs")
  : path.join(__dirname, "../logs");
const DEV_LOG_FILE = path.join(LOGS_DIR, "dev-errors.log");

function ensureLogsDir() {
  try {
    if (!fs.existsSync(LOGS_DIR)) {
      fs.mkdirSync(LOGS_DIR, { recursive: true, mode: 0o700 });
    }
  } catch (e) {
    console.error("Falha ao criar diretório de logs:", e);
  }
}

// Rotação: passando de 1 MB o log atual vira .1 (o .1 anterior é destruído)
const LOG_MAX_BYTES = 1024 * 1024;
function rotateLogIfNeeded() {
  try {
    if (!fs.existsSync(DEV_LOG_FILE) || fs.statSync(DEV_LOG_FILE).size < LOG_MAX_BYTES) return;
    const old = `${DEV_LOG_FILE}.1`;
    if (fs.existsSync(old)) fs.unlinkSync(old);
    fs.renameSync(DEV_LOG_FILE, old);
  } catch (_) {}
}

// Grava o erro no arquivo de log, exibe no terminal com formatação e notifica o frontend.
// Todo texto passa por redactSecrets: cookies, tokens e query strings nunca chegam ao disco.
function writeDevErrorLog(entry) {
  const source = entry.source || "BACKEND";
  const type = entry.type || "Error";
  const message = redactSecrets(entry.message || "");
  const stack = redactSecrets(entry.stack || "");
  const extra = entry.extra ? redactDeep(entry.extra) : null;
  ensureLogsDir();
  rotateLogIfNeeded();
  const timestamp = new Date().toISOString();
  const formattedDate = new Date().toLocaleTimeString("pt-BR", { hour12: false });
  const logEntry = `[${timestamp}] [${source.toUpperCase()}] [${type}]\n` +
    `Mensagem: ${message}\n` +
    (stack ? `Stack:\n${stack}\n` : "") +
    (extra ? `Detalhes: ${JSON.stringify(extra, null, 2)}\n` : "") +
    "-".repeat(70) + "\n";

  try {
    fs.appendFileSync(DEV_LOG_FILE, logEntry, "utf-8");
  } catch (err) {
    console.error("Erro ao salvar log no arquivo:", err);
  }

  // Cores ANSI para destacar no terminal do desenvolvedor
  const colors = {
    reset: "\x1b[0m",
    redBg: "\x1b[41m",
    magentaBg: "\x1b[45m",
    white: "\x1b[37m",
    bold: "\x1b[1m",
    yellow: "\x1b[33m",
    cyan: "\x1b[36m",
    gray: "\x1b[90m"
  };

  const tagBg = source === "BACKEND" ? colors.redBg : colors.magentaBg;
  console.error(`\n${tagBg}${colors.white}${colors.bold} [DEV ERROR LOG] [${source}] ${formattedDate} ${colors.reset} ${colors.yellow}${type}:${colors.reset} ${message}`);
  if (stack) {
    console.error(`${colors.gray}${stack}${colors.reset}`);
  }

  // Notificar janela principal (frontend) para que o dev fique ligado na tela
  if (IS_DEV && mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
    try {
      mainWindow.webContents.send("dev-error-event", {
        id: "err-" + Date.now() + "-" + Math.random().toString(36).substring(2, 8),
        source: source.toUpperCase(),
        type,
        message,
        stack,
        extra,
        timestamp
      });
    } catch (_) {}
  }
}

// Intercepta erros globais no Node/Electron (Backend)
process.on("uncaughtException", (error) => {
  writeDevErrorLog({
    source: "BACKEND",
    type: "UncaughtException",
    message: error?.message || String(error),
    stack: error?.stack || ""
  });
});

process.on("unhandledRejection", (reason) => {
  const message = reason instanceof Error ? reason.message : String(reason);
  const stack = reason instanceof Error ? reason.stack : "";
  writeDevErrorLog({
    source: "BACKEND",
    type: "UnhandledPromiseRejection",
    message,
    stack
  });
});

// ==========================================
// Configuração Geral e Modo de Execução
// ==========================================
// Dev só com a flag explícita --dev E app não empacotado (variável de ambiente sozinha não ativa dev)
const IS_DEV = process.argv.includes("--dev") && !app.isPackaged;
const DEV_URL = process.env.VITE_DEV_SERVER_URL || "http://localhost:5173";

// Produção: sem depuração remota/inspetor (qualquer processo local poderia ler memória e sessão do app)
if (app.isPackaged) {
  const debugFlag = process.argv.some((a) => /^--(remote-debugging-(port|pipe)|inspect(-brk|-port)?|js-flags)\b/i.test(a));
  if (debugFlag || app.commandLine.hasSwitch("remote-debugging-port")) {
    console.error("[Segurança] Flags de depuração são recusadas no app instalado.");
    app.exit(1);
  }
}

// Instância única: um segundo processo não pode abrir outra janela sobre o mesmo cofre (só em produção)
const HAS_INSTANCE_LOCK = IS_DEV || app.requestSingleInstanceLock();
if (!HAS_INSTANCE_LOCK) app.quit();
app.on("second-instance", () => {
  if (mainWindow && !mainWindow.isDestroyed()) {
    if (mainWindow.isMinimized()) mainWindow.restore();
    mainWindow.focus();
  }
});

// Só o build do app (dist/) é "página do app": file:// fora dele nunca recebe a electronAPI
const DIST_URL_PREFIX = pathToFileURL(path.join(__dirname, "../dist")).href.toLowerCase();
function isAppFileUrl(url) {
  return typeof url === "string" && url.toLowerCase().startsWith(`${DIST_URL_PREFIX}/`);
}

// User-Agent padrão do Google Chrome para a janela principal do app
const CHROME_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

// User-Agent da janela de autenticação.
// O Google cruza o User-Agent "Chrome" com os Client Hints (Sec-CH-UA) e com APIs exclusivas do Chrome;
// no Electron essas informações não batem e o login é bloqueado ("Navegador não seguro").
// Um User-Agent Firefox é coerente com a AUSÊNCIA de Client Hints (o Firefox não os envia),
// o que elimina a inconsistência mais usada na detecção. Atualize a versão periodicamente.
const AUTH_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:150.0) Gecko/20100101 Firefox/150.0";

// Partição dedicada da janela de login.
// SEM o prefixo "persist:" → os cookies vivem apenas em memória e nunca são gravados no
// banco SQLite do Chromium (que no Electron fica em texto claro por padrão). Zero-Plaintext.
const AUTH_PARTITION = "ytm_auth_secure";
const AUTH_LOGIN_URL =
  "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const AUTH_SUCCESS_HOST = "music.youtube.com";
const AUTH_COOKIE_NAMES = new Set(["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID", "SID", "LOGIN_INFO"]);

const REVOKED_SESSION_MESSAGE =
  "Sua sessão do Google foi encerrada ou revogada (ex.: troca de senha ou logout remoto). " +
  "Por segurança, as credenciais locais foram apagadas. Conecte-se novamente.";

// Vazio: o renderer mostra o bonequinho padrão (componente Avatar)
const DEFAULT_AVATAR = "";

// Configura o User-Agent padrão global do Electron antes da criação de janelas
app.userAgentFallback = CHROME_USER_AGENT;

// Desabilita recursos de WebAuthentication que disparam o pop-up nativo do Windows de chave de segurança física (USB)
app.commandLine.appendSwitch("disable-features", "WebAuthentication,WebAuthnExtensions,WebAuthenticationUI");

let mainWindow = null;

// ==========================================
// Perfil Público (único dado que cruza a ponte IPC)
// ==========================================

// Lista branca de campos: garante que nenhum cookie/token seja enviado ao React por acidente
function toPublicProfile(data = {}) {
  return {
    isConnected: true,
    name: typeof data.name === "string" ? data.name : "Sua Conta Google",
    // E-mail/canal só quando o Google informar de fato (nada inventado)
    email: typeof data.email === "string" ? data.email : "",
    avatar: typeof data.avatar === "string" ? data.avatar : DEFAULT_AVATAR,
    isPremium: !!data.isPremium,
    channelId: typeof data.channelId === "string" ? data.channelId : "",
    syncedPlaylists: Number.isFinite(data.syncedPlaylists) ? data.syncedPlaylists : 0,
    syncedLikes: Number.isFinite(data.syncedLikes) ? data.syncedLikes : 0,
    lastSync: typeof data.lastSync === "string" ? data.lastSync : "Agora mesmo",
    security: {
      vaultEncrypted: true,
      backend: "Windows DPAPI"
    }
  };
}

// Perfil exibido quando a sessão foi capturada, mas o Innertube ainda não respondeu
function buildFallbackProfile() {
  return toPublicProfile({
    name: "Conta Google Conectada",
    avatar: DEFAULT_AVATAR
  });
}

// ==========================================
// Innertube (executado SOMENTE no processo principal)
// ==========================================
const NETWORK_ERROR_RE = /(fetch failed|ENOTFOUND|ETIMEDOUT|ECONNRESET|ECONNREFUSED|EAI_AGAIN|ENETUNREACH|ERR_INTERNET_DISCONNECTED|ERR_NETWORK_CHANGED|ERR_NAME_NOT_RESOLVED|ERR_CONNECTION_\w+|ERR_TIMED_OUT|socket hang up|network)/i;
// Só sinais inequívocos de sessão inválida. 403 NÃO entra: o YouTube devolve 403 por rate limit,
// verificação de bot e restrição regional sem a sessão ter sido revogada (e "revoked" apaga o cofre).
const AUTH_ERROR_RE = /(status code 401|must be signed in|not logged in|login required|unauthenticated|unauthorized)/i;

// Classifica a falha para diferenciar "sem internet" de "sessão revogada pelo Google"
function classifyInnertubeError(err) {
  const text = `${err?.message || ""} ${err?.code || ""} ${err?.cause?.code || ""} ${err?.cause?.message || ""}`;
  if (NETWORK_ERROR_RE.test(text)) return "offline";
  if (AUTH_ERROR_RE.test(text)) return "revoked";
  return "error";
}

/**
 * Consulta a conta real com a sessão do usuário.
 * Retorna { status: "ok" | "revoked" | "offline" | "error", account? }
 */
async function fetchAccountWithInnertube(sessionData) {
  if (!looksLikeAuthenticatedSession(sessionData)) {
    return { status: "revoked" };
  }

  let yt;
  try {
    const { Innertube, UniversalCache } = require("youtubei.js");
    if (typeof sessionData === "object" && sessionData.type === "oauth" && sessionData.tokens) {
      yt = await Innertube.create({
        cache: new UniversalCache(false)
      });
      await yt.session.signIn(sessionData.tokens);
    } else {
      yt = await Innertube.create({
        cookie: typeof sessionData === "string" ? sessionData : "",
        cache: new UniversalCache(false)
      });
    }
  } catch (err) {
    const status = classifyInnertubeError(err);
    console.warn("[Auth] Falha ao inicializar Innertube:", err?.message);
    return { status: status === "revoked" ? "revoked" : status };
  }

  let name = "Sua Conta Google";
  let avatar = DEFAULT_AVATAR;
  let playlistsCount = 0;
  let likesCount = 0;

  try {
    const info = await yt.account.getInfo();
    const accountData = info?.contents?.contents?.[0];
    if (accountData?.account_name?.text) {
      name = accountData.account_name.text;
    }
    // youtubei.js 18: account_photo é um array de Thumbnail (maior primeiro), não { thumbnails }
    const photos = accountData?.account_photo;
    const photoUrl = (Array.isArray(photos) ? photos : photos?.thumbnails)?.[0]?.url;
    if (typeof photoUrl === "string" && photoUrl.startsWith("https://")) {
      avatar = photoUrl;
    }
  } catch (e) {
    const status = classifyInnertubeError(e);
    if (status === "revoked" || status === "offline") {
      return { status };
    }
    console.warn("[Auth] Informações detalhadas de conta:", e?.message);
  }

  // Biblioteca pessoal só responde com sessão por cookie (OAuth recebe HTTP 400 no YouTube Music)
  try {
    if (typeof sessionData === "string") {
      playlistsCount = (await ytmusic.libraryPlaylists(yt)).length;
      const liked = await yt.music.getPlaylist("LM");
      likesCount = (liked?.items || liked?.contents || []).length;
    }
  } catch (e) {
    if (classifyInnertubeError(e) === "revoked") {
      return { status: "revoked" };
    }
    console.warn("[Auth] Biblioteca detalhada:", e?.message);
  }

  return {
    status: "ok",
    account: toPublicProfile({
      name,
      avatar,
      syncedPlaylists: playlistsCount,
      syncedLikes: likesCount,
      lastSync: "Agora mesmo"
    })
  };
}

// ==========================================
// Sessão Isolada de Autenticação (Sandbox)
// ==========================================
let authSessionConfigured = false;

function getAuthSession() {
  const authSession = session.fromPartition(AUTH_PARTITION);
  if (!authSessionConfigured) {
    authSessionConfigured = true;
    authSession.setUserAgent(AUTH_USER_AGENT);

    // Cabeçalhos coerentes: UA Firefox e nenhum Client Hint do Chromium
    authSession.webRequest.onBeforeSendHeaders((details, callback) => {
      const headers = { ...details.requestHeaders };
      for (const key of Object.keys(headers)) {
        if (key.toLowerCase().startsWith("sec-ch-ua")) delete headers[key];
      }
      headers["User-Agent"] = AUTH_USER_AGENT;
      callback({ cancel: false, requestHeaders: headers });
    });

    // Nenhuma permissão sensível (câmera, microfone, notificações, geolocalização...) para páginas da janela de login
    authSession.setPermissionRequestHandler((_webContents, _permission, callback) => callback(false));
    authSession.setPermissionCheckHandler(() => false);
    authSession.setDevicePermissionHandler(() => false);
    authSession.on("will-download", (event) => event.preventDefault());

    authSession.on("select-webauthn-account", (event, _details, callback) => {
      event.preventDefault();
      if (typeof callback === "function") callback();
    });
  }
  return authSession;
}

// Limpa por completo a partição de autenticação (cookies, cache, storage)
async function wipeAuthSession() {
  try {
    const authSession = getAuthSession();
    await authSession.clearStorageData();
    await authSession.clearCache();
    await authSession.clearAuthCache();
    return true;
  } catch (err) {
    console.warn("[Auth] Falha ao limpar partição de autenticação:", err?.message);
    return false;
  }
}

// Origem do Vite: só é confiável em modo dev. Em produção, localhost:5173 nunca recebe a electronAPI.
function isDevOrigin(url) {
  if (!IS_DEV) return false;
  try {
    return new URL(url).origin === new URL(DEV_URL).origin;
  } catch (_) {
    return false;
  }
}

// Só abre no navegador do sistema links https de hostnames exatos do Google/YouTube (ver security-utils)
function openExternalSafe(url) {
  if (!isExternalOpenAllowed(url)) return false;
  shell.openExternal(new URL(url).href).catch(() => {});
  return true;
}

// Navegação da janela de login: lista fechada de domínios (o hostname precisa TERMINAR exatamente num deles,
// evita "google.evil.com"), sem subdomínios de conteúdo de terceiros (sites./docs./script.google.com...)
const isGoogleOrYouTubeHost = isLoginNavHost;

let pendingLogin = null;
let activeAuthWindow = null;

/**
 * Abre a janela oficial do Google em sandbox, captura os cookies em memória,
 * destrói a janela e sela a sessão no cofre DPAPI.
 * Retorna apenas o perfil público para o frontend.
 */
function startSecureGoogleLogin() {
  // Impede múltiplas janelas de login simultâneas
  if (pendingLogin) {
    if (activeAuthWindow && !activeAuthWindow.isDestroyed()) activeAuthWindow.focus();
    return pendingLogin;
  }

  pendingLogin = new Promise((resolve) => {
    (async () => {
      const authSession = getAuthSession();
      // Sempre começa limpa: nunca reaproveita cookies de uma tentativa anterior
      await wipeAuthSession();

      if (!isEncryptionAvailable()) {
        resolve({
          success: false,
          error: "A proteção de credenciais do Windows (DPAPI) não está disponível neste usuário. O login foi bloqueado para não salvar a sessão sem criptografia."
        });
        return;
      }

      const authWindow = new BrowserWindow({
        width: 520,
        height: 720,
        title: "Login seguro — Conta Google / YouTube Music",
        parent: mainWindow || undefined,
        modal: !!mainWindow,
        autoHideMenuBar: true,
        backgroundColor: "#ffffff",
        webPreferences: {
          session: authSession,
          nodeIntegration: false,
          contextIsolation: true,
          sandbox: true,
          webSecurity: true,
          allowRunningInsecureContent: false,
          spellcheck: false,
          devTools: IS_DEV
          // Sem preload: nenhum script do app é injetado nas páginas do Google
        }
      });
      activeAuthWindow = authWindow;
      authWindow.webContents.setUserAgent(AUTH_USER_AGENT);

      let settled = false;
      let captured = false;
      let finalizing = false;
      let pollTimer = null;

      const onCookieChanged = (_event, cookie, _cause, removed) => {
        if (!removed && cookie && AUTH_COOKIE_NAMES.has(cookie.name)) {
          tryFinalize();
        }
      };

      const cleanupListeners = () => {
        if (pollTimer) clearInterval(pollTimer);
        pollTimer = null;
        authSession.cookies.removeListener("changed", onCookieChanged);
      };

      const settle = (result) => {
        if (settled) return;
        settled = true;
        cleanupListeners();
        resolve(result);
      };

      const tryFinalize = async () => {
        if (settled || finalizing || authWindow.isDestroyed()) return;

        let parsedUrl;
        try {
          parsedUrl = new URL(authWindow.webContents.getURL());
        } catch (_) {
          return;
        }

        // Validação estrita: protocolo HTTPS e HOSTNAME exatamente music.youtube.com
        // (impede que "continue=https://music.youtube.com" na URL do Google gere falso-positivo)
        if (parsedUrl.protocol !== "https:" || parsedUrl.hostname !== AUTH_SUCCESS_HOST) return;

        finalizing = true;
        try {
          // Apenas os cookies que o navegador enviaria para music.youtube.com (sem duplicatas de .google.com)
          const cookies = await authSession.cookies.get({ url: `https://${AUTH_SUCCESS_HOST}` });
          const hasAuthToken = cookies.some((c) => AUTH_COOKIE_NAMES.has(c.name));
          if (!hasAuthToken || settled) return;

          const cookieString = cookies.map((c) => `${c.name}=${c.value}`).join("; ");

          // Fecha e destrói a janela imediatamente — a página do Google sai da memória
          captured = true;
          cleanupListeners();
          if (!authWindow.isDestroyed()) authWindow.destroy();

          try {
            saveSecureSession(cookieString);
          } catch (err) {
            await wipeAuthSession();
            settle({ success: false, error: "Não foi possível selar a sessão no cofre DPAPI: " + err.message });
            return;
          }

          // Os cookies já estão no cofre: a partição em memória não precisa mais deles
          await wipeAuthSession();

          const result = await fetchAccountWithInnertube(cookieString);
          if (result.status === "revoked") {
            clearSecureSession();
            settle({ success: false, error: "O Google não confirmou a sessão recém-criada. Tente novamente." });
            return;
          }

          settle({ success: true, account: result.account || buildFallbackProfile() });
        } catch (err) {
          console.error("[Auth] Erro ao capturar a sessão:", err?.message);
          captured = true;
          if (!authWindow.isDestroyed()) authWindow.destroy();
          await wipeAuthSession();
          settle({ success: false, error: err?.message || "Falha ao capturar a sessão." });
        } finally {
          finalizing = false;
        }
      };

      // Captura nativa: eventos de navegação + alteração de cookies na camada de rede do Chromium
      authSession.cookies.on("changed", onCookieChanged);
      authWindow.webContents.on("did-navigate", () => tryFinalize());
      authWindow.webContents.on("did-navigate-in-page", () => tryFinalize());
      authWindow.webContents.on("did-finish-load", () => tryFinalize());
      // Rede de segurança: se os cookies forem gravados após o último evento de navegação
      pollTimer = setInterval(() => tryFinalize(), 1000);

      // Janela de login só navega por HTTPS em hosts Google/YouTube (bloqueia downgrade e sites de terceiros)
      const blockUntrustedNavigation = (event, url) => {
        if (!isGoogleOrYouTubeHost(url)) {
          event.preventDefault();
          writeDevErrorLog({ source: "BACKEND", type: "AuthNavigationBlocked", message: `Navegação bloqueada na janela de login: ${url}` });
        }
      };

      // Pop-ups: somente do próprio Google (mesma sessão isolada); o restante vai para o navegador do sistema
      const lockDownAuthContents = (contents) => {
        contents.on("will-navigate", blockUntrustedNavigation);
        contents.on("will-redirect", blockUntrustedNavigation);
        contents.setWindowOpenHandler(({ url }) => {
          if (isGoogleOrYouTubeHost(url)) {
            return {
              action: "allow",
              overrideBrowserWindowOptions: {
                parent: authWindow,
                autoHideMenuBar: true,
                webPreferences: { nodeIntegration: false, contextIsolation: true, sandbox: true, devTools: IS_DEV }
              }
            };
          }
          return { action: "deny" };
        });
        // Pop-ups herdam as mesmas restrições da janela de login
        contents.on("did-create-window", (child) => lockDownAuthContents(child.webContents));
      };
      lockDownAuthContents(authWindow.webContents);

      authWindow.on("closed", () => {
        activeAuthWindow = null;
        if (!settled && !captured) {
          wipeAuthSession();
          settle({ success: false, cancelled: true, error: "Janela de login fechada antes da conclusão." });
        }
      });

      authWindow.loadURL(AUTH_LOGIN_URL).catch((err) => {
        // ERR_ABORTED é esperado quando há redirecionamentos rápidos
        if (!String(err?.message).includes("ERR_ABORTED")) {
          console.warn("[Auth] Falha ao carregar página de login:", err?.message);
        }
      });
    })().catch((err) => {
      resolve({ success: false, error: err?.message || "Falha ao iniciar o login seguro." });
    });
  }).finally(() => {
    pendingLogin = null;
    activeAuthWindow = null;
  });

  return pendingLogin;
}

let activeDeviceAuth = null;
const DEVICE_VERIFICATION_URL = "https://www.google.com/device";

/**
 * Fluxo de Login Oficial da Google via Navegador Padrão do Sistema (RFC 8252 / Google Device Flow)
 * Abre o Chrome/Edge padrão do usuário, evitando 100% o bloqueio "Esse navegador não é seguro".
 */
async function startGoogleDeviceLogin() {
  if (activeDeviceAuth) {
    try { activeDeviceAuth.cancel(); } catch (_) {}
    activeDeviceAuth = null;
  }

  let cancelled = false;

  return new Promise(async (resolve) => {
    try {
      const { Innertube, UniversalCache } = require("youtubei.js");
      const yt = await Innertube.create({ cache: new UniversalCache(false) });

      // Limite próprio: cancela se o usuário não concluir em 15 min
      const timeoutId = setTimeout(() => {
        if (cancelled) return;
        cancelled = true;
        activeDeviceAuth = null;
        const msg = "Tempo esgotado para autorizar o dispositivo. Tente novamente.";
        if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
          mainWindow.webContents.send("auth:device-login-error", msg);
        }
        resolve({ success: false, error: msg });
      }, 15 * 60 * 1000);

      activeDeviceAuth = {
        cancel: () => {
          cancelled = true;
          clearTimeout(timeoutId);
          resolve({ success: false, cancelled: true });
        }
      };

      yt.session.on("auth-pending", (data) => {
        if (cancelled) return;
        // Só aceita a URL de verificação se for o endpoint oficial do Google; senão usa o fixo
        let verificationUrl = DEVICE_VERIFICATION_URL;
        try {
          const parsed = new URL(data.verification_url);
          if (
            parsed.protocol === "https:" &&
            /^(www\.)?google\.com$/i.test(parsed.hostname) &&
            parsed.pathname.startsWith("/device")
          ) {
            verificationUrl = parsed.href;
          }
        } catch (_) {}
        // Abre o navegador padrão do sistema (onde o usuário já tem sua conta Google logada)
        openExternalSafe(verificationUrl);

        // Envia o código e link para exibição na UI
        if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
          mainWindow.webContents.send("auth:device-code-received", {
            userCode: data.user_code,
            verificationUrl,
            expiresIn: data.expires_in || 1800
          });
        }
      });

      yt.session.on("auth", async ({ credentials }) => {
        if (cancelled) return;
        clearTimeout(timeoutId);
        activeDeviceAuth = null;

        try {
          const session = { type: "oauth", tokens: credentials };
          saveSecureSession(session);
          const result = await fetchAccountWithInnertube(session);
          // Token recusado: não deixa credencial inválida gravada no cofre
          if (result.status === "revoked") {
            clearSecureSession();
            throw new Error("O Google recusou a autorização deste dispositivo.");
          }
          const account = result.account || buildFallbackProfile();

          if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
            mainWindow.webContents.send("auth:device-login-success", account);
          }
          resolve({ success: true, account });
        } catch (err) {
          try { clearSecureSession(); } catch (_) {}
          const msg = "Erro ao concluir o login: " + (err?.message || "falha desconhecida");
          if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
            mainWindow.webContents.send("auth:device-login-error", msg);
          }
          resolve({ success: false, error: msg });
        }
      });

      yt.session.on("auth-error", (err) => {
        if (cancelled) return;
        clearTimeout(timeoutId);
        activeDeviceAuth = null;
        const msg = err?.message || "Erro na autorização do dispositivo no Google.";
        if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
          mainWindow.webContents.send("auth:device-login-error", msg);
        }
        resolve({ success: false, error: msg });
      });

      yt.session.signIn().catch((err) => {
        if (cancelled) return;
        clearTimeout(timeoutId);
        activeDeviceAuth = null;
        resolve({ success: false, error: err?.message || "Falha ao iniciar autenticação oficial com o Google." });
      });
    } catch (err) {
      activeDeviceAuth = null;
      resolve({ success: false, error: err?.message || "Erro ao conectar com o serviço de autenticação do Google." });
    }
  });
}

/**
 * Purga de credenciais.
 * - normal (logout): cofre + partição de login + cookies/storage do app
 * - full (pânico): tudo acima + todo armazenamento e caches da sessão principal
 */
/**
 * Encerra a sessão também no servidor do Google (melhor esforço, 5 s).
 * - OAuth: revoga o refresh/access token no endpoint oficial.
 * - Cookie: chama o logout do Google com os cookies, invalidando a sessão.
 * Falha de rede não impede a purga local.
 */
async function revokeRemoteSession(sessionData) {
  const signal = AbortSignal.timeout(5000);
  try {
    if (sessionData && typeof sessionData === "object" && sessionData.type === "oauth") {
      const token = sessionData.tokens?.refresh_token || sessionData.tokens?.access_token;
      if (!token) return false;
      const res = await fetch("https://oauth2.googleapis.com/revoke", {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ token }).toString(),
        signal
      });
      return res.ok;
    }
    if (typeof sessionData === "string" && sessionData) {
      const res = await fetch("https://accounts.google.com/Logout", {
        headers: { Cookie: sessionData, "User-Agent": CHROME_USER_AGENT },
        redirect: "manual",
        signal
      });
      return res.status < 400;
    }
  } catch (err) {
    console.warn("[Auth] Não foi possível revogar a sessão no Google:", err?.message);
  }
  return false;
}

async function purgeCredentials({ full = false, revoke = false } = {}) {
  const report = { vault: false, authPartition: false, appSession: false, remoteRevoked: false };

  // Fecha uma janela de login aberta, se houver
  if (activeAuthWindow && !activeAuthWindow.isDestroyed()) activeAuthWindow.destroy();

  // Login por código em andamento não pode regravar o cofre depois da purga
  if (activeDeviceAuth) {
    try { activeDeviceAuth.cancel(); } catch (_) {}
    activeDeviceAuth = null;
  }

  // Guarda a sessão em memória para revogar no Google DEPOIS da purga local (a revogação pode levar 5 s)
  const sessionToRevoke = revoke ? loadSecureSession() : null;

  report.vault = clearSecureSession();
  ytmusic.reset(); // descarta o cliente Innertube (guarda os cookies em memória)
  report.authPartition = await wipeAuthSession();
  await player.destroy({ wipe: true }); // fecha o player e esquece os cookies copiados

  try {
    if (full) {
      await session.defaultSession.clearStorageData();
      await session.defaultSession.clearCache();
      await session.defaultSession.clearAuthCache();
      await session.defaultSession.clearHostResolverCache();
    } else {
      await session.defaultSession.clearStorageData({
        storages: ["cookies", "localstorage", "cachestorage"]
      });
    }
    report.appSession = true;
  } catch (err) {
    console.warn("[Auth] Falha ao limpar sessão principal:", err?.message);
  }

  if (full) {
    // Pânico: PIN/preferências e logs (podem conter nomes de faixas e erros) também são destruídos
    report.lockSettings = lock.wipe();
    report.logs = wipeLogs();
  }

  report.vaultRemoved = !hasSecureSession();

  // Só em logout/pânico pedidos pelo usuário; melhor esforço, não bloqueia nem desfaz a purga local
  if (sessionToRevoke) report.remoteRevoked = await revokeRemoteSession(sessionToRevoke);
  return report;
}

// Sobrescreve e remove os arquivos de log (dev-errors.log e a rotação .1)
function wipeLogs() {
  try {
    for (const file of [DEV_LOG_FILE, `${DEV_LOG_FILE}.1`]) shredFile(file);
    return true;
  } catch (_) {
    return false;
  }
}

// ==========================================
// Isolamento IPC: somente a janela principal do app pode chamar canais sensíveis
// ==========================================
function isTrustedSender(event) {
  if (!mainWindow || mainWindow.isDestroyed()) return false;
  if (event.sender !== mainWindow.webContents) return false;

  const frameUrl = event.senderFrame?.url || "";
  if (isAppFileUrl(frameUrl)) return true;
  return isDevOrigin(frameUrl);
}

// Canais que continuam respondendo com o app bloqueado (PIN)
const LOCK_EXEMPT = new Set(["auth:get-account", "auth:security-status", "update:get-version"]);
const isLockExempt = (channel) => channel.startsWith("security:") || LOCK_EXEMPT.has(channel);

// Limites de taxa por canal [máximo, janela em ms]
const RATE_LIMITS = {
  "ytm:search": [15, 10_000],
  "ytm:like": [10, 10_000],
  "ytm:playlist-add": [10, 10_000],
  "ytm:lyrics": [20, 10_000],
  "ytm:cover-color": [20, 10_000],
  "player:load": [20, 10_000],
  "auth:google-login": [6, 60_000],
  "auth:google-sandbox-login": [6, 60_000],
  "auth:start-device-login": [6, 60_000],
  "auth:sync-library": [6, 60_000],
  "open-external": [10, 10_000],
  "auth:get-account": [10, 10_000],
  "auth:logout": [6, 60_000],
  "auth:panic-purge": [6, 60_000],
  "update:check": [6, 60_000],
  "security:unlock": [10, 10_000],
  "security:set-pin": [6, 60_000],
  "security:remove-pin": [6, 60_000],
  "security:set-autolock": [10, 10_000],
  "security:set-lyrics-external": [10, 10_000]
};
const DEFAULT_YTM_LIMIT = [40, 10_000];

function limiterFor(channel) {
  const cfg = RATE_LIMITS[channel] || (channel.startsWith("ytm:") ? DEFAULT_YTM_LIMIT : null);
  return cfg ? createRateLimiter({ max: cfg[0], windowMs: cfg[1] }) : null;
}

function secureHandle(channel, handler) {
  const limiter = limiterFor(channel);
  ipcMain.handle(channel, async (event, ...args) => {
    if (!isTrustedSender(event)) {
      writeDevErrorLog({
        source: "BACKEND",
        type: "IpcSenderRejected",
        message: `Chamada IPC "${channel}" recusada: remetente não autorizado.`,
        extra: { url: event.senderFrame?.url || null }
      });
      throw new Error("Remetente IPC não autorizado.");
    }
    if (lock.isLocked() && !isLockExempt(channel)) throw new Error("O app está bloqueado.");
    if (limiter && !limiter()) throw new Error("Muitas requisições. Aguarde um instante.");
    return handler(event, ...args);
  });
}

// ==========================================
// Janela Principal
// ==========================================
function createMainWindow() {
  mainWindow = new BrowserWindow({
    width: 1380,
    height: 880,
    minWidth: 1024,
    minHeight: 680,
    title: "YiMusic — Desktop Pro",
    backgroundColor: "#030305",
    frame: true, // Ou false se desejar janela 100% frameless
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      webSecurity: true,
      // DevTools só em dev: no app instalado permitiria contornar o bloqueio por PIN pelo console
      devTools: IS_DEV,
      // Sinaliza ao preload que ferramentas de desenvolvimento podem ser expostas
      additionalArguments: IS_DEV ? ["--yimusic-dev"] : []
    }
  });

  // Carrega diretamente o build compilado de alta performance ou o servidor local se passado --dev
  const indexPath = path.join(__dirname, "../dist/index.html");

  if (IS_DEV) {
    mainWindow.loadURL(DEV_URL);

    // Se o Vite demorar alguns milissegundos a mais na primeira inicialização, tenta reconectar
    mainWindow.webContents.on("did-fail-load", () => {
      setTimeout(() => {
        if (mainWindow && !mainWindow.isDestroyed()) {
          mainWindow.loadURL(DEV_URL);
        }
      }, 500);
    });
  } else if (fs.existsSync(indexPath)) {
    mainWindow.loadFile(indexPath);
  } else {
    mainWindow.loadURL(DEV_URL);
  }

  // Links externos abrem no navegador do sistema; a janela do app nunca carrega sites de terceiros
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    openExternalSafe(url);
    return { action: "deny" };
  });

  mainWindow.webContents.on("will-navigate", (event, url) => {
    const isAppUrl = isAppFileUrl(url) || isDevOrigin(url);
    if (!isAppUrl) {
      event.preventDefault();
      openExternalSafe(url);
    }
  });

  mainWindow.on("closed", () => {
    mainWindow = null;
    // A janela oculta do player também conta para "window-all-closed": sem isso o app não encerra
    player.destroy();
  });
}

// Validação estrita de TLS: qualquer certificado inválido é recusado (nunca aceitar MitM)
app.on("certificate-error", (event, _webContents, url, error, _certificate, callback) => {
  event.preventDefault();
  callback(false);
  writeDevErrorLog({ source: "BACKEND", type: "TlsCertificateRejected", message: `Certificado recusado (${error}) para ${url}` });
});

// Nenhuma tag <webview> pode ser anexada (evita contornar o sandbox)
app.on("web-contents-created", (_event, contents) => {
  contents.on("will-attach-webview", (event) => event.preventDefault());
});

// Handlers IPC para Controles de Janela e Autenticação
app.whenReady().then(() => {
  if (!HAS_INSTANCE_LOCK) return;

  // App instalado sem menu padrão (atalhos de DevTools/reload do menu do Electron)
  if (!IS_DEV) Menu.setApplicationMenu(null);

  // Janela principal (sessão padrão): nenhuma permissão de dispositivo/página é concedida
  // (câmera, microfone, geolocalização, notificações, USB/HID/serial...) e nada é baixado em disco.
  const mainSession = session.defaultSession;
  mainSession.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
  mainSession.setPermissionCheckHandler(() => false);
  mainSession.setDevicePermissionHandler(() => false);
  mainSession.on("will-download", (event) => event.preventDefault());

  // CSP também por cabeçalho (cobre o dev server e adiciona frame-ancestors, que <meta> ignora)
  mainSession.webRequest.onHeadersReceived((details, callback) => {
    const csp = isDevOrigin(details.url) ? DEV_CSP : isAppFileUrl(details.url) ? PROD_CSP_HEADER : null;
    if (!csp || details.resourceType !== "mainFrame") return callback({});
    callback({ responseHeaders: { ...details.responseHeaders, "Content-Security-Policy": [csp] } });
  });

  // Mascarar cabeçalhos Sec-Ch-Ua para evitar o bloqueio "Navegador ou app não seguro" da Google
  session.defaultSession.webRequest.onBeforeSendHeaders((details, callback) => {
    const headers = { ...details.requestHeaders };
    headers["User-Agent"] = CHROME_USER_AGENT;
    delete headers["Sec-Ch-Ua"];
    delete headers["Sec-Ch-Ua-Mobile"];
    delete headers["Sec-Ch-Ua-Platform"];
    delete headers["sec-ch-ua"];
    delete headers["sec-ch-ua-mobile"];
    delete headers["sec-ch-ua-platform"];
    callback({ cancel: false, requestHeaders: headers });
  });

  // Intercepta e suprime requisições WebAuthn (Passkeys / Chaves USB) para que o Google não acione o diálogo do Windows
  session.defaultSession.on("select-webauthn-account", (event, _details, callback) => {
    event.preventDefault();
    if (typeof callback === "function") callback();
  });

  lock.init({
    onLockChange: (locked) => {
      if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send("security:locked", locked);
    }
  });

  createMainWindow();

  // Auto-update (só app instalado)
  registerUpdater({
    secureHandle,
    getWindow: () => mainWindow,
    enabled: app.isPackaged && !IS_DEV,
    onError: (err) => writeDevErrorLog({ source: "BACKEND", type: "UpdaterError", message: err?.message || String(err) })
  });

  // Controles de Janela
  ipcMain.on("window-minimize", (event) => {
    if (isTrustedSender(event) && mainWindow && !mainWindow.isDestroyed()) mainWindow.minimize();
  });

  ipcMain.on("window-maximize", (event) => {
    if (!isTrustedSender(event) || !mainWindow || mainWindow.isDestroyed()) return;
    if (mainWindow.isMaximized()) {
      mainWindow.unmaximize();
    } else {
      mainWindow.maximize();
    }
  });

  ipcMain.on("window-close", (event) => {
    if (isTrustedSender(event) && mainWindow && !mainWindow.isDestroyed()) mainWindow.close();
  });

  // ==========================================
  // IPC Handlers - Autenticação Segura
  // ==========================================

  // Verificar se há uma conta já salva no cofre ao iniciar
  const handleGetAccount = async () => {
    const savedCookie = loadSecureSession();
    if (!savedCookie) {
      // Cofre existe mas o DPAPI está indisponível: não desconectar à força
      if (hasSecureSession() && !isEncryptionAvailable()) {
        return { isConnected: false, reason: "locked" };
      }
      return { isConnected: false, reason: "no-session" };
    }

    const result = await fetchAccountWithInnertube(savedCookie);
    if (result.status === "ok") {
      return { isConnected: true, account: result.account };
    }
    if (result.status === "revoked") {
      await purgeCredentials({ full: false });
      return { isConnected: false, reason: "revoked", message: REVOKED_SESSION_MESSAGE };
    }
    // offline / erro temporário: mantém a sessão e o perfil local
    return { isConnected: false, reason: result.status };
  };
  secureHandle("auth:get-account", handleGetAccount);

  // Status de segurança exibido na interface (somente booleanos/rótulos — nada sensível)
  secureHandle("auth:security-status", async () => {
    return {
      encryptionAvailable: isEncryptionAvailable(),
      vaultPresent: hasSecureSession(),
      backend: process.platform === "win32" ? "Windows DPAPI" : "safeStorage do sistema",
      cipher: process.platform === "win32" ? "AES-256-GCM (chave protegida por DPAPI)" : "Chaveiro do sistema",
      authPartition: "Em memória (efêmera)",
      rendererHasCookies: false,
      devToolsEnabled: IS_DEV
    };
  });

  // Logout (desconexão normal)
  const handleLogoutAction = async () => {
    const report = await purgeCredentials({ full: false, revoke: true });
    return { success: report.vaultRemoved, report };
  };
  secureHandle("auth:logout", handleLogoutAction);

  // Purga de Emergência (Panic Purge)
  secureHandle("auth:panic-purge", async () => {
    const report = await purgeCredentials({ full: true, revoke: true });
    writeDevErrorLog({
      source: "BACKEND",
      type: "PanicPurge",
      message: "Purga de emergência executada: cofre destruído e sessões limpas.",
      extra: report
    });
    return { success: report.vaultRemoved, report };
  });

  // Sincronizar biblioteca manualmente (com auditoria de validade da sessão)
  const handleSyncAction = async () => {
    const savedCookie = loadSecureSession();
    if (!savedCookie) {
      return { success: false, error: "Nenhuma sessão ativa encontrada" };
    }
    const result = await fetchAccountWithInnertube(savedCookie);
    if (result.status === "ok") {
      return { success: true, account: result.account };
    }
    if (result.status === "revoked") {
      await purgeCredentials({ full: false });
      return { success: false, revoked: true, error: REVOKED_SESSION_MESSAGE };
    }
    if (result.status === "offline") {
      return { success: false, offline: true, error: "Sem conexão com os servidores do YouTube. Tente novamente em instantes." };
    }
    return { success: false, error: "Não foi possível sincronizar agora." };
  };
  secureHandle("auth:sync-library", handleSyncAction);

  // Fluxo de Login Oficial da Google via Navegador Padrão do Sistema (RFC 8252 / Google Device Flow)
  secureHandle("auth:start-device-login", async () => startGoogleDeviceLogin());
  secureHandle("auth:cancel-device-login", async () => {
    if (activeDeviceAuth) {
      activeDeviceAuth.cancel();
      activeDeviceAuth = null;
    }
    return { success: true };
  });

  // Redireciona auth:google-login para o Device Flow oficial
  secureHandle("auth:google-login", async () => startGoogleDeviceLogin());
  secureHandle("auth:google-sandbox-login", async () => startSecureGoogleLogin());

  // [SOMENTE DESENVOLVIMENTO] Importação manual de cookie — indisponível no app de produção
  if (IS_DEV) {
    secureHandle("auth:dev-login-with-cookie", async (_event, cookieString) => {
      if (!cookieString || typeof cookieString !== "string" || cookieString.trim().length < 10) {
        return { success: false, error: "O cookie fornecido está vazio ou é inválido." };
      }
      const trimmedCookie = cookieString.trim();
      if (!looksLikeAuthenticatedSession(trimmedCookie)) {
        return { success: false, error: "O cookie não contém tokens de autenticação (SAPISID/SID)." };
      }

      try {
        saveSecureSession(trimmedCookie);
      } catch (err) {
        return { success: false, error: "Não foi possível selar a sessão no cofre DPAPI: " + err.message };
      }

      const result = await fetchAccountWithInnertube(trimmedCookie);
      if (result.status === "revoked") {
        clearSecureSession();
        return { success: false, error: "O Google recusou este cookie (sessão expirada ou inválida)." };
      }
      return { success: true, account: result.account || buildFallbackProfile() };
    });
  }

  // ==========================================
  // IPC Handlers - YouTube Music (dados reais via Innertube)
  // ==========================================
  const ytmHandle = (channel, fn) => {
    secureHandle(channel, async (_event, arg) => {
      try {
        return { success: true, data: await fn(arg) };
      } catch (err) {
        const status = classifyInnertubeError(err);
        console.warn(`[YTM] ${channel}:`, redactSecrets(err?.message));
        if (err?.needsCookie) return { success: false, needsCookie: true, error: err.message };
        writeDevErrorLog({ source: "BACKEND", type: "YtmError", message: `${channel}: ${err?.message || String(err)}` });
        return {
          success: false,
          offline: status === "offline",
          revoked: status === "revoked",
          error:
            status === "offline"
              ? "Sem conexão com o YouTube Music."
              : status === "revoked"
                ? REVOKED_SESSION_MESSAGE
                : "Não foi possível carregar os dados do YouTube Music."
        };
      }
    });
  };
  // Validação estrita de entrada: o renderer é tratado como não confiável
  const invalid = () => {
    throw new Error("Parâmetro inválido.");
  };
  const needBrowseId = (id) => (isBrowseId(id) ? id : invalid());
  const needVideoId = (id) => (isVideoId(id) ? id : invalid());

  ytmHandle("ytm:search", (q) => {
    const query = cleanText(q);
    return query ? ytmusic.search(query) : invalid();
  });
  ytmHandle("ytm:home", () => ytmusic.home());
  ytmHandle("ytm:library", () => ytmusic.library());
  ytmHandle("ytm:liked", () => ytmusic.likedSongs());
  ytmHandle("ytm:playlist", (id) => ytmusic.playlist(needBrowseId(id)));
  ytmHandle("ytm:album", (id) => ytmusic.album(needBrowseId(id)));
  ytmHandle("ytm:related", (id) => ytmusic.related(needVideoId(id)));
  ytmHandle("ytm:like", (a) => ytmusic.setLike({ id: needVideoId(a?.id), like: a?.like === true }));
  ytmHandle("ytm:playlist-add", (a) =>
    ytmusic.addToPlaylist({ playlistId: needBrowseId(a?.playlistId), videoId: needVideoId(a?.videoId) })
  );
  ytmHandle("ytm:cover-color", (url) => (isCoverUrl(url) ? coverColors(url) : invalid()));
  ytmHandle("ytm:lyrics", (t) =>
    ytmusic.lyrics({
      id: isVideoId(t?.id) ? t.id : "",
      title: cleanText(t?.title),
      artist: cleanText(t?.artist),
      album: cleanText(t?.album),
      duration: Math.max(0, Math.min(Number(t?.duration) || 0, 24 * 3600))
    })
  );

  // ==========================================
  // IPC Handlers - Player (janela oculta do YouTube Music)
  // ==========================================
  player.init({
    sessionProvider: () => loadSecureSession(),
    getMainWindow: () => mainWindow,
    isAllowedUrl: isPlayerHost,
    userAgent: CHROME_USER_AGENT,
    isDev: IS_DEV,
    // Só em dev: YIMUSIC_SHOW_PLAYER=1 mostra a janela do player para depurar
    showWindow: IS_DEV && process.env.YIMUSIC_SHOW_PLAYER === "1",
    onError: (err) => writeDevErrorLog({ source: "BACKEND", type: "PlayerError", message: err?.message || String(err) })
  });

  secureHandle("player:load", async (_event, arg) => {
    try {
      if (!isVideoId(arg?.id)) throw new Error("Faixa inválida.");
      await player.load(arg.id, arg?.autoplay !== false);
      return { success: true };
    } catch (err) {
      writeDevErrorLog({ source: "BACKEND", type: "PlayerError", message: `player:load: ${err?.message || String(err)}` });
      return { success: false, error: "Não foi possível iniciar o player do YouTube Music." };
    }
  });
  // Comandos sem resposta: remetente confiável, app desbloqueado, taxa limitada e valor validado
  const playerSend = (channel, fn) => {
    const allow = createRateLimiter({ max: 200, windowMs: 1000 });
    ipcMain.on(channel, (event, arg) => {
      if (!isTrustedSender(event) || lock.isLocked() || !allow()) return;
      fn(arg);
    });
  };
  playerSend("player:play", () => player.command("play"));
  playerSend("player:pause", () => player.command("pause"));
  playerSend("player:seek", (s) => {
    const seconds = sanitizeSeek(s);
    if (seconds !== null) player.command("seek", seconds);
  });
  playerSend("player:volume", (v) => {
    const volume = sanitizeVolume(v);
    if (volume !== null) player.command("volume", volume);
  });
  playerSend("player:eq", (gains) => {
    const eq = sanitizeEq(gains);
    if (eq) player.command("eq", eq);
  });

  // ==========================================
  // IPC Handlers - Segurança local (PIN, bloqueio automático, privacidade)
  // ==========================================
  const secHandle = (channel, fn) => secureHandle(channel, (_event, arg) => fn(arg));
  secHandle("security:get-state", () => lock.getState());
  secHandle("security:lock", () => lock.lock());
  secHandle("security:unlock", (pin) => lock.unlock(typeof pin === "string" ? pin : ""));
  secHandle("security:set-pin", (a) => lock.setPin({ pin: a?.pin, currentPin: a?.currentPin }));
  secHandle("security:remove-pin", (a) => lock.removePin({ currentPin: a?.currentPin }));
  secHandle("security:set-autolock", (minutes) => lock.setAutoLock(Number(minutes)));
  secHandle("security:set-lyrics-external", (enabled) => lock.setLyricsExternal(enabled === true));

  // Abrir links externos no navegador padrão do sistema (Chrome, Edge, etc.)
  secureHandle("open-external", async (_event, url) => {
    if (typeof url === "string" && url.length <= 2048 && openExternalSafe(url)) {
      return { success: true };
    }
    return { success: false, error: "URL inválida ou host não permitido" };
  });

  // ==========================================
  // IPC Handlers - Dev Error Log (somente modo dev; ausentes em produção)
  // ==========================================
  const devHandle = (channel, handler) => {
    if (IS_DEV) secureHandle(channel, handler);
  };

  if (IS_DEV) ipcMain.on("dev-error-from-frontend", (event, errorData) => {
    if (!isTrustedSender(event)) return;
    writeDevErrorLog({
      source: "FRONTEND",
      type: errorData?.type || "FrontendError",
      message: errorData?.message || "Erro não especificado no front-end",
      stack: errorData?.stack || "",
      extra: errorData?.extra || null
    });
  });

  devHandle("dev-error-test-backend", async (_event, customMsg) => {
    const errorMsg = customMsg || "Simulação de teste: Erro disparado no processo principal (Backend/Node.js)!";
    const testError = new Error(errorMsg);
    writeDevErrorLog({
      source: "BACKEND",
      type: "TestBackendError",
      message: testError.message,
      stack: testError.stack
    });
    return { success: true, message: errorMsg };
  });

  devHandle("dev-error-clear", async () => {
    try {
      if (fs.existsSync(DEV_LOG_FILE)) {
        fs.writeFileSync(DEV_LOG_FILE, "", "utf-8");
      }
      return { success: true };
    } catch (e) {
      return { success: false, error: e.message };
    }
  });

  devHandle("dev-error-open-log", async () => {
    try {
      ensureLogsDir();
      if (!fs.existsSync(DEV_LOG_FILE)) {
        fs.writeFileSync(DEV_LOG_FILE, "# Dev Error Log criado em " + new Date().toISOString() + "\n", "utf-8");
      }
      await shell.openPath(DEV_LOG_FILE);
      return { success: true, path: DEV_LOG_FILE };
    } catch (e) {
      return { success: false, error: e.message };
    }
  });

  devHandle("dev-error-get-info", async () => {
    try {
      ensureLogsDir();
      const exists = fs.existsSync(DEV_LOG_FILE);
      let size = 0;
      if (exists) {
        size = fs.statSync(DEV_LOG_FILE).size;
      }
      return { exists, path: DEV_LOG_FILE, size };
    } catch (e) {
      return { exists: false, path: DEV_LOG_FILE, size: 0, error: e.message };
    }
  });

  app.on("activate", () => {
    if (BrowserWindow.getAllWindows().length === 0) createMainWindow();
  });
}).catch((err) => {
  // Falha na inicialização: sem isso o app ficaria vivo, sem janela
  console.error("[Boot] Falha ao iniciar o app:", err?.message);
  app.exit(1);
});

app.on("before-quit", () => {
  player.destroy();
});

app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});
