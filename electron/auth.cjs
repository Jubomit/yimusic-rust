// Autenticação Google: perfil público, login por janela sandbox (cookie) e por código (OAuth TV),
// revogação no Google e purga local. Ver docs/AUTH_AND_SECURITY.md.
const { BrowserWindow, session } = require("electron");
const {
  saveSecureSession,
  loadSecureSession,
  clearSecureSession,
  hasSecureSession,
  isEncryptionAvailable,
  looksLikeAuthenticatedSession
} = require("./vault.cjs");
const ytmusic = require("./ytmusic.cjs");
const player = require("./player.cjs");
const lock = require("./lock.cjs");
const { isLoginNavHost } = require("./security-utils.cjs");
const { IS_DEV, CHROME_USER_AGENT, openExternalSafe } = require("./app-env.cjs");
const { writeDevErrorLog, wipeLogs } = require("./logging.cjs");

let getMainWindow = () => null;
function init({ getMainWindow: getter }) {
  getMainWindow = getter;
}

// Envia um evento à janela principal, se ela ainda existir
function sendToMain(channel, payload) {
  const mainWindow = getMainWindow();
  if (mainWindow && !mainWindow.isDestroyed() && mainWindow.webContents) {
    mainWindow.webContents.send(channel, payload);
  }
}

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
        cache: new UniversalCache(false),
        retrieve_player: false // só perfil/biblioteca: sem baixar o player.js (trava o main ~200 ms)
      });
      await yt.session.signIn(sessionData.tokens);
    } else {
      yt = await Innertube.create({
        cookie: typeof sessionData === "string" ? sessionData : "",
        cache: new UniversalCache(false),
        retrieve_player: false // só perfil/biblioteca: sem baixar o player.js (trava o main ~200 ms)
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

      const mainWindow = getMainWindow();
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
        } catch {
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

      // Janela de login só navega por HTTPS em hosts Google/YouTube (lista fechada, sem subdomínios de
      // conteúdo de terceiros como sites./docs./script.google.com; bloqueia downgrade e sites de terceiros)
      const blockUntrustedNavigation = (event, url) => {
        if (!isLoginNavHost(url)) {
          event.preventDefault();
          writeDevErrorLog({ source: "BACKEND", type: "AuthNavigationBlocked", message: `Navegação bloqueada na janela de login: ${url}` });
        }
      };

      // Pop-ups: somente do próprio Google (mesma sessão isolada); o restante vai para o navegador do sistema
      const lockDownAuthContents = (contents) => {
        contents.on("will-navigate", blockUntrustedNavigation);
        contents.on("will-redirect", blockUntrustedNavigation);
        contents.setWindowOpenHandler(({ url }) => {
          if (isLoginNavHost(url)) {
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

// Cancela um login por código em andamento (resolve a promessa pendente como cancelado)
function cancelDeviceLogin() {
  if (activeDeviceAuth) {
    try { activeDeviceAuth.cancel(); } catch {}
    activeDeviceAuth = null;
  }
}

/**
 * Fluxo de Login Oficial da Google via Navegador Padrão do Sistema (RFC 8252 / Google Device Flow)
 * Abre o Chrome/Edge padrão do usuário, evitando 100% o bloqueio "Esse navegador não é seguro".
 */
function startGoogleDeviceLogin() {
  cancelDeviceLogin();

  let cancelled = false;
  let timeoutId = null;
  // O youtubei.js consulta o token num setInterval que ele não expõe: depois de cancelar, toda requisição
  // responde "access_denied" e o próprio laço para (antes seguia consultando o Google até expirar)
  const stoppableFetch = (input, init) =>
    cancelled
      ? Promise.resolve(new Response(JSON.stringify({ error: "access_denied" }), { status: 400, headers: { "content-type": "application/json" } }))
      : fetch(input, init);

  return new Promise((resolve) => {
    // Cancelar vale desde já: também durante o Innertube.create (antes o cancelamento era ignorado aqui)
    activeDeviceAuth = {
      cancel: () => {
        cancelled = true;
        clearTimeout(timeoutId);
        resolve({ success: false, cancelled: true });
      }
    };

    (async () => {
      const { Innertube, UniversalCache } = require("youtubei.js");
      const yt = await Innertube.create({ cache: new UniversalCache(false), retrieve_player: false, fetch: stoppableFetch });
      if (cancelled) return;

      // Limite próprio: cancela se o usuário não concluir em 15 min
      timeoutId = setTimeout(() => {
        if (cancelled) return;
        cancelled = true;
        activeDeviceAuth = null;
        const msg = "Tempo esgotado para autorizar o dispositivo. Tente novamente.";
        sendToMain("auth:device-login-error", msg);
        resolve({ success: false, error: msg });
      }, 15 * 60 * 1000);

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
        } catch {}
        // Abre o navegador padrão do sistema (onde o usuário já tem sua conta Google logada)
        openExternalSafe(verificationUrl);

        // Envia o código e link para exibição na UI
        sendToMain("auth:device-code-received", {
          userCode: data.user_code,
          verificationUrl,
          expiresIn: data.expires_in || 1800
        });
      });

      yt.session.on("auth", async ({ credentials }) => {
        if (cancelled) return;
        cancelled = true; // terminou: o laço de consulta do youtubei.js não volta a chamar o Google
        clearTimeout(timeoutId);
        activeDeviceAuth = null;

        try {
          const sessionData = { type: "oauth", tokens: credentials };
          saveSecureSession(sessionData);
          const result = await fetchAccountWithInnertube(sessionData);
          // Token recusado: não deixa credencial inválida gravada no cofre
          if (result.status === "revoked") {
            clearSecureSession();
            throw new Error("O Google recusou a autorização deste dispositivo.");
          }
          const account = result.account || buildFallbackProfile();

          sendToMain("auth:device-login-success", account);
          resolve({ success: true, account });
        } catch (err) {
          try { clearSecureSession(); } catch {}
          const msg = "Erro ao concluir o login: " + (err?.message || "falha desconhecida");
          sendToMain("auth:device-login-error", msg);
          resolve({ success: false, error: msg });
        }
      });

      yt.session.on("auth-error", (err) => {
        if (cancelled) return;
        cancelled = true;
        clearTimeout(timeoutId);
        activeDeviceAuth = null;
        const msg = err?.message || "Erro na autorização do dispositivo no Google.";
        sendToMain("auth:device-login-error", msg);
        resolve({ success: false, error: msg });
      });

      yt.session.signIn().catch((err) => {
        if (cancelled) return;
        clearTimeout(timeoutId);
        activeDeviceAuth = null;
        resolve({ success: false, error: err?.message || "Falha ao iniciar autenticação oficial com o Google." });
      });
    })().catch((err) => {
      if (cancelled) return;
      cancelled = true;
      activeDeviceAuth = null;
      resolve({ success: false, error: err?.message || "Erro ao conectar com o serviço de autenticação do Google." });
    });
  });
}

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

/**
 * Purga de credenciais.
 * - normal (logout): cofre + partição de login + cookies/storage do app
 * - full (pânico): tudo acima + todo armazenamento e caches da sessão principal
 */
async function purgeCredentials({ full = false, revoke = false } = {}) {
  const report = { vault: false, authPartition: false, appSession: false, remoteRevoked: false };

  // Fecha uma janela de login aberta, se houver
  if (activeAuthWindow && !activeAuthWindow.isDestroyed()) activeAuthWindow.destroy();

  // Login por código em andamento não pode regravar o cofre depois da purga
  cancelDeviceLogin();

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

// Há login em andamento (janela do Google aberta ou código de dispositivo pendente)?
function isLoginInProgress() {
  return !!pendingLogin || !!activeDeviceAuth || !!(activeAuthWindow && !activeAuthWindow.isDestroyed());
}

module.exports = {
  init,
  isLoginInProgress,
  REVOKED_SESSION_MESSAGE,
  buildFallbackProfile,
  classifyInnertubeError,
  fetchAccountWithInnertube,
  startSecureGoogleLogin,
  startGoogleDeviceLogin,
  cancelDeviceLogin,
  purgeCredentials
};
