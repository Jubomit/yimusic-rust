// Autenticação Google: perfil público, login pelo navegador padrão (cookie via CDP), janela sandbox
// (legado) e por código (OAuth TV), revogação no Google e purga local. Ver docs/AUTH_AND_SECURITY.md.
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
// [FEATURE:DOWNLOADS] INÍCIO
const downloads = require("./downloads.cjs");
// [FEATURE:DOWNLOADS] FIM
const { isLoginNavHost, classifyInnertubeError } = require("./security-utils.cjs");
const { isPremiumFromAccountMenu, isGuestLibraryError, isSignedOutSession } = require("./account-utils.cjs");
const { IS_DEV, CHROME_USER_AGENT, openExternalSafe, apiFetch, netFetch, wipeNetPartitions } = require("./app-env.cjs");
const { writeDevErrorLog, wipeLogs } = require("./logging.cjs");
const browserLogin = require("./browser-login.cjs");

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
// Usa o Chrome com a versão real do Chromium embutido: o UA e os Client Hints (Sec-CH-UA) ficam
// coerentes. O UA Firefox anterior não batia com navigator.vendor/Client Hints do Chromium e o
// Google passou a recusar o login em /signin/rejected.
const AUTH_USER_AGENT = CHROME_USER_AGENT;

// Partição dedicada da janela de login.
// SEM o prefixo "persist:" → os cookies vivem apenas em memória e nunca são gravados no
// banco SQLite do Chromium (que no Electron fica em texto claro por padrão). Zero-Plaintext.
const AUTH_PARTITION = "ytm_auth_secure";
const AUTH_LOGIN_URL =
  "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const AUTH_SUCCESS_HOST = "music.youtube.com";
const AUTH_COOKIE_NAMES = new Set(["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID", "SID", "LOGIN_INFO"]);
// Só estes autorizam o Innertube (SAPISIDHASH). SID/LOGIN_INFO sozinhos chegam antes do resto da cadeia
// SetSID: capturar nesse instante salvava uma sessão incompleta, que o YouTube Music tratava como visitante.
const AUTH_STRONG_COOKIE_NAMES = new Set(["SAPISID", "__Secure-3PAPISID"]);
const AUTH_LOGIN_TIMEOUT_MS = 10 * 60 * 1000;
const AUTH_CONFIRM_ATTEMPTS = 3;
const AUTH_CONFIRM_DELAY_MS = 1500;
// Páginas do Google que significam "este navegador não é aceito" (sem saída pelo app)
const AUTH_REJECTED_PATH_RE = /\/signin\/(?:v\d\/)?rejected|\/signin\/(?:v\d\/)?deniedsigninrejected/i;

const REJECTED_BROWSER_MESSAGE =
  "O Google recusou a janela de login deste app. Use \"Colar cookies do navegador\" nas opções avançadas ou o login por código.";

const REVOKED_SESSION_MESSAGE =
  "Sua sessão do Google foi encerrada ou revogada (ex.: troca de senha ou logout remoto). " +
  "Por segurança, as credenciais locais foram apagadas. Conecte-se novamente.";

// Cookie ainda no cofre, mas o Google já o trata como visitante: nada é apagado, só pede novo login
const SIGNED_OUT_MESSAGE =
  "Sua conta Google está desconectada (a sessão expirou). Entre de novo para ver biblioteca, curtidas e playlists.";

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
    // true/false só quando o YouTube informou; sem informação fica undefined (a UI não afirma "free")
    isPremium: typeof data.isPremium === "boolean" ? data.isPremium : undefined,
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
// classifyInnertubeError: security-utils.cjs (a busca em ytmusic.cjs também usa)

/**
 * Consulta a conta real com a sessão do usuário.
 * Retorna { status: "ok" | "revoked" | "offline" | "error", account? }
 */
async function fetchAccountWithInnertube(sessionData, { strict = false } = {}) {
  if (!looksLikeAuthenticatedSession(sessionData)) {
    return { status: "revoked" };
  }

  let yt;
  try {
    const { Innertube, UniversalCache } = require("youtubei.js");
    if (typeof sessionData === "object" && sessionData.type === "oauth" && sessionData.tokens) {
      yt = await Innertube.create({
        cache: new UniversalCache(false),
        fetch: apiFetch,
        retrieve_player: false // só perfil/biblioteca: sem baixar o player.js (trava o main ~200 ms)
      });
      await yt.session.signIn(sessionData.tokens);
    } else {
      yt = await Innertube.create({
        cookie: typeof sessionData === "string" ? sessionData : "",
        cache: new UniversalCache(false),
        fetch: apiFetch,
        retrieve_player: false // só perfil/biblioteca: sem baixar o player.js (trava o main ~200 ms)
      });
    }
  } catch (err) {
    const status = classifyInnertubeError(err);
    console.warn("[Auth] Falha ao inicializar Innertube:", err?.message);
    return { status: status === "revoked" ? "revoked" : status };
  }

  let name = "Sua Conta Google";
  let nameFound = false;
  let avatar = DEFAULT_AVATAR;
  let playlistsCount = 0;
  let likesCount = 0;
  let libraryGuestPage = false;

  try {
    const info = await yt.account.getInfo();
    const accountData = info?.contents?.contents?.[0];
    if (accountData?.account_name?.text) {
      name = accountData.account_name.text;
      nameFound = true;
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

  // Plano: o menu da conta (web) só mostra "Benefícios do Premium" para assinante. Só cookie; falha = desconhecido.
  let isPremium;
  if (typeof sessionData === "string") {
    try {
      const menu = await yt.actions.execute("/account/account_menu");
      isPremium = isPremiumFromAccountMenu(menu?.data);
    } catch (e) {
      if (classifyInnertubeError(e) === "revoked") return { status: "revoked" };
      console.warn("[Auth] Plano da conta:", e?.message);
    }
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
    if (isGuestLibraryError(e)) libraryGuestPage = true;
    console.warn("[Auth] Biblioteca detalhada:", e?.message);
  }

  // Login novo: a conta só vale se o Google devolveu o nome dela (visitante não tem) ou se a biblioteca
  // veio com conteúdo pessoal (visitante também não tem). Sem isso o app "logava" com perfil genérico e a
  // biblioteca vinha como página de visitante. A segunda prova evita recusar uma conta real quando o
  // getInfo() quebra por mudança de parser do youtubei.js.
  const libraryProof = playlistsCount > 0 || likesCount > 0;
  if (strict && typeof sessionData === "string" && !nameFound && !libraryProof) {
    return { status: "unconfirmed" };
  }
  // Cofre com cookie que o Google já trata como visitante (venceu sem 401): sem sinal de conta real
  if (!strict && isSignedOutSession({ isCookie: typeof sessionData === "string", nameFound, libraryGuestPage, playlistsCount, likesCount })) {
    return { status: "signed-out" };
  }

  return {
    status: "ok",
    account: toPublicProfile({
      name,
      avatar,
      isPremium,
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

    // UA Chrome coerente com os Client Hints do Chromium embutido (sem remover sec-ch-ua*)
    authSession.webRequest.onBeforeSendHeaders((details, callback) => {
      const headers = { ...details.requestHeaders, "User-Agent": AUTH_USER_AGENT };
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

// Login novo não confirmado: devolve a sessão anterior ao cofre. Sem sessão anterior (ou se a
// restauração falhar), limpa o cofre para nunca deixar uma credencial não confirmada gravada.
function restoreVault(previousSession) {
  try {
    if (previousSession) {
      saveSecureSession(previousSession);
      return;
    }
  } catch (err) {
    console.error("[Auth] Não foi possível restaurar a sessão anterior:", err?.message);
  }
  clearSecureSession();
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
      // Sessão anterior no cofre (restaurada se o login novo não for confirmado)
      let previousSession = null;
      let vaultWritten = false;
      let pollTimer = null;
      let timeoutTimer = null;
      let lastCookieNames = "";
      const steps = [];

      // Rastro do login sem dados pessoais: só host + caminho (nunca query/fragmento) e nomes de cookie.
      // Vai ao log apenas quando o login falha, para dar para diagnosticar depois.
      const noteStep = (what, extra) => {
        steps.push(extra ? `${what} ${JSON.stringify(extra)}` : what);
        if (steps.length > 40) steps.shift();
      };
      const flushSteps = (type, message) => {
        writeDevErrorLog({ source: "BACKEND", type, message, extra: { steps: [...steps] } });
      };
      const describeUrl = (rawUrl) => {
        try {
          const u = new URL(rawUrl);
          return `${u.protocol}//${u.hostname}${u.pathname}`;
        } catch {
          return "(url inválida)";
        }
      };

      const onCookieChanged = (_event, cookie, _cause, removed) => {
        if (!removed && cookie && AUTH_COOKIE_NAMES.has(cookie.name)) {
          tryFinalize();
        }
      };

      const cleanupListeners = () => {
        if (pollTimer) clearInterval(pollTimer);
        pollTimer = null;
        if (timeoutTimer) clearTimeout(timeoutTimer);
        timeoutTimer = null;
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
          // Espera o SAPISID: com só SID/LOGIN_INFO a cadeia de cookies do Google ainda não terminou
          const hasAuthToken = cookies.some((c) => AUTH_STRONG_COOKIE_NAMES.has(c.name));
          if (!hasAuthToken || settled) {
            const seen = cookies.map((c) => c.name).sort().join(",");
            if (!settled && seen !== lastCookieNames) {
              lastCookieNames = seen;
              noteStep("Aguardando cookies de autenticação em music.youtube.com", { cookies: seen });
            }
            return;
          }

          const cookieString = cookies.map((c) => `${c.name}=${c.value}`).join("; ");
          const capturedNames = cookies.map((c) => c.name).sort().join(",");

          // Fecha e destrói a janela imediatamente — a página do Google sai da memória
          captured = true;
          cleanupListeners();
          if (!authWindow.isDestroyed()) authWindow.destroy();

          // Guarda a sessão anterior antes de substituí-la pelo login novo
          previousSession = loadSecureSession();
          try {
            saveSecureSession(cookieString);
            vaultWritten = true;
          } catch (err) {
            await wipeAuthSession();
            settle({ success: false, error: "Não foi possível selar a sessão no cofre DPAPI: " + err.message });
            return;
          }

          // Os cookies já estão no cofre: a partição em memória não precisa mais deles
          await wipeAuthSession();

          // O Google às vezes demora a reconhecer a sessão nova: tenta de novo antes de desistir
          let result = await fetchAccountWithInnertube(cookieString, { strict: true });
          for (let attempt = 1; attempt < AUTH_CONFIRM_ATTEMPTS && (result.status === "unconfirmed" || result.status === "error"); attempt++) {
            await new Promise((r) => setTimeout(r, AUTH_CONFIRM_DELAY_MS));
            result = await fetchAccountWithInnertube(cookieString, { strict: true });
          }

          if (result.status === "revoked" || result.status === "unconfirmed") {
            restoreVault(previousSession);
            writeDevErrorLog({
              source: "BACKEND",
              type: "AuthSessionNotConfirmed",
              message: `Sessão recém-criada não confirmada pelo Google (status: ${result.status}).`,
              extra: { cookies: capturedNames, steps: [...steps] }
            });
            settle({ success: false, error: "O Google não confirmou a sessão recém-criada. Tente novamente." });
            return;
          }
          if (result.status === "offline") {
            restoreVault(previousSession);
            settle({ success: false, error: "Sem conexão para confirmar a sessão. Verifique a internet e tente de novo." });
            return;
          }
          // Erro persistente após as tentativas: não aceita como logado com perfil genérico
          if (result.status !== "ok") {
            restoreVault(previousSession);
            writeDevErrorLog({
              source: "BACKEND",
              type: "AuthSessionNotConfirmed",
              message: `Sessão recém-criada não confirmada após ${AUTH_CONFIRM_ATTEMPTS} tentativas (status: ${result.status}).`,
              extra: { cookies: capturedNames, steps: [...steps] }
            });
            settle({ success: false, error: "Não foi possível confirmar sua conta no Google agora. Tente novamente em instantes." });
            return;
          }

          settle({ success: true, account: result.account || buildFallbackProfile() });
        } catch (err) {
          console.error("[Auth] Erro ao capturar a sessão:", err?.message);
          flushSteps("AuthCaptureError", err?.message || "Falha ao capturar a sessão.");
          captured = true;
          if (!authWindow.isDestroyed()) authWindow.destroy();
          if (vaultWritten) restoreVault(previousSession);
          await wipeAuthSession();
          settle({ success: false, error: err?.message || "Falha ao capturar a sessão." });
        } finally {
          finalizing = false;
        }
      };

      // Captura nativa: eventos de navegação + alteração de cookies na camada de rede do Chromium
      authSession.cookies.on("changed", onCookieChanged);
      // Página "navegador recusado" do Google: não há o que esperar, avisa em vez de deixar a janela presa
      const onNavigated = (_event, navUrl) => {
        const where = describeUrl(navUrl);
        noteStep(`Navegou: ${where}`);
        let pathname = "";
        try { pathname = new URL(navUrl).pathname; } catch {}
        if (!settled && !captured && AUTH_REJECTED_PATH_RE.test(pathname)) {
          flushSteps("AuthBrowserRejected", `O Google recusou a janela de login em ${where}.`);
          captured = true;
          if (!authWindow.isDestroyed()) authWindow.destroy();
          wipeAuthSession();
          settle({ success: false, reason: "browser-rejected", error: REJECTED_BROWSER_MESSAGE });
          return;
        }
        tryFinalize();
      };
      authWindow.webContents.on("did-navigate", onNavigated);
      authWindow.webContents.on("did-navigate-in-page", onNavigated);
      authWindow.webContents.on("did-fail-load", (_event, code, desc, failedUrl, isMainFrame) => {
        if (isMainFrame && code !== -3) noteStep(`Falha ao carregar ${describeUrl(failedUrl)}: ${code} ${desc}`);
      });
      // Sem isso a janela ficava aberta para sempre numa tela intermediária do Google
      timeoutTimer = setTimeout(() => {
        if (settled || captured) return;
        flushSteps("AuthLoginTimeout", "Login sandbox sem conclusão em 10 minutos.");
        captured = true;
        if (!authWindow.isDestroyed()) authWindow.destroy();
        wipeAuthSession();
        settle({ success: false, error: "O login demorou demais e foi cancelado. Tente de novo." });
      }, AUTH_LOGIN_TIMEOUT_MS);
      authWindow.webContents.on("did-finish-load", () => tryFinalize());
      // Rede de segurança: se os cookies forem gravados após o último evento de navegação
      pollTimer = setInterval(() => tryFinalize(), 1000);

      // Janela de login só navega por HTTPS em hosts Google/YouTube (lista fechada, sem subdomínios de
      // conteúdo de terceiros como sites./docs./script.google.com; bloqueia downgrade e sites de terceiros)
      const blockUntrustedNavigation = (event, url) => {
        if (!isLoginNavHost(url)) {
          event.preventDefault();
          noteStep(`Bloqueado: ${describeUrl(url)}`);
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
          flushSteps("AuthWindowClosed", "Janela de login fechada antes da conclusão.");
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
      : apiFetch(input, init);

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

        // Sessão anterior no cofre (restaurada se o login novo for recusado)
        let previousSession = null;
        let vaultWritten = false;
        try {
          const sessionData = { type: "oauth", tokens: credentials };
          previousSession = loadSecureSession();
          saveSecureSession(sessionData);
          vaultWritten = true;
          const result = await fetchAccountWithInnertube(sessionData);
          // Token recusado: não deixa credencial inválida gravada no cofre
          if (result.status === "revoked") {
            restoreVault(previousSession);
            throw new Error("O Google recusou a autorização deste dispositivo.");
          }
          const account = result.account || buildFallbackProfile();

          sendToMain("auth:device-login-success", account);
          resolve({ success: true, account });
        } catch (err) {
          try { if (vaultWritten) restoreVault(previousSession); } catch {}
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

let pendingBrowserLogin = null;
let activeBrowserLogin = null;

// Cancela o login pelo navegador (fecha a janela e apaga o perfil temporário)
function cancelBrowserLogin() {
  if (!activeBrowserLogin) return;
  try {
    activeBrowserLogin.cancel();
  } catch {}
  activeBrowserLogin = null;
}

/**
 * Login automático pelo navegador padrão (Chromium). Abre uma janela real com perfil temporário,
 * captura os cookies via CDP, valida no Innertube e sela no cofre. Sem copiar/colar do DevTools.
 */
function startBrowserLogin() {
  if (pendingBrowserLogin) return pendingBrowserLogin;

  pendingBrowserLogin = (async () => {
    const browser = browserLogin.findChromiumBrowser();
    if (!browser) {
      return {
        success: false,
        reason: "no-browser",
        error: "Nenhum navegador Chromium encontrado. Use \"Colar cookies do navegador\" nas opções avançadas."
      };
    }

    let cancelled = false;
    const capture = browserLogin.captureCookies({
      executable: browser.executable,
      loginUrl: AUTH_LOGIN_URL,
      timeoutMs: AUTH_LOGIN_TIMEOUT_MS,
      onProgress: (step) => sendToMain("auth:browser-login-progress", step)
    });
    activeBrowserLogin = {
      cancel: () => {
        cancelled = true;
        capture.cancel();
      }
    };

    try {
      const captured = await capture.promise;
      if (cancelled || captured.cancelled) return { success: false, cancelled: true };
      if (captured.error) {
        return { success: false, reason: captured.reason || "error", error: captured.error };
      }

      // Usuário estava no navegador: traz o app de volta para a frente
      const mainWindow = getMainWindow();
      if (mainWindow && !mainWindow.isDestroyed()) {
        if (mainWindow.isMinimized()) mainWindow.restore();
        mainWindow.show();
        mainWindow.focus();
      }
      sendToMain("auth:browser-login-progress", "Validando a conta no YouTube Music...");

      let result = await fetchAccountWithInnertube(captured.cookieString, { strict: true });
      for (
        let attempt = 1;
        !cancelled && attempt < AUTH_CONFIRM_ATTEMPTS && (result.status === "unconfirmed" || result.status === "error");
        attempt++
      ) {
        await new Promise((r) => setTimeout(r, AUTH_CONFIRM_DELAY_MS));
        if (cancelled) return { success: false, cancelled: true };
        result = await fetchAccountWithInnertube(captured.cookieString, { strict: true });
      }

      if (cancelled) return { success: false, cancelled: true };
      if (result.status === "offline") {
        return { success: false, reason: "offline", error: "Sem conexão para confirmar a sessão. Verifique a internet e tente de novo." };
      }
      if (result.status !== "ok") {
        writeDevErrorLog({
          source: "BACKEND",
          type: "BrowserLoginNotConfirmed",
          message: `Sessão do navegador não confirmada (status: ${result.status}).`,
          extra: { browser: browser.name }
        });
        return {
          success: false,
          reason: "validation-failed",
          error: "O Google não confirmou a sessão do navegador. Tente novamente."
        };
      }

      try {
        saveSecureSession(captured.cookieString);
      } catch (err) {
        return { success: false, reason: "vault-failed", error: "Não foi possível selar a sessão no cofre DPAPI: " + err.message };
      }
      return { success: true, account: result.account || buildFallbackProfile(), browser: browser.name };
    } finally {
      activeBrowserLogin = null;
    }
  })()
    .catch((err) => ({
      success: false,
      reason: "launch-failed",
      error: err?.message || "Falha ao abrir o navegador."
    }))
    .finally(() => {
      activeBrowserLogin = null;
      pendingBrowserLogin = null;
    });

  return pendingBrowserLogin;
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
      const res = await netFetch("https://oauth2.googleapis.com/revoke", {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ token }).toString(),
        signal
      });
      return res.ok;
    }
    if (typeof sessionData === "string" && sessionData) {
      const res = await netFetch("https://accounts.google.com/Logout", {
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

  // Login por código ou pelo navegador em andamento não pode regravar o cofre depois da purga
  cancelDeviceLogin();
  cancelBrowserLogin();

  // Guarda a sessão em memória para revogar no Google DEPOIS da purga local (a revogação pode levar 5 s)
  const sessionToRevoke = revoke ? loadSecureSession() : null;

  report.vault = clearSecureSession();
  ytmusic.reset(); // descarta o cliente Innertube (guarda os cookies em memória)
  report.authPartition = await wipeAuthSession();
  report.playerPartition = await player.destroy({ wipe: true }); // fecha o player e esquece os cookies copiados
  report.netPartitions = await wipeNetPartitions(); // cache HTTP do Innertube/LRCLIB
  // [FEATURE:DOWNLOADS] INÍCIO — encerra extrator e limpa cookies em memória da partição de downloads
  report.downloaderPartition = await downloads.stopWorker({ wipeSession: true });
  // [FEATURE:DOWNLOADS] FIM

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
    // [FEATURE:DOWNLOADS] INÍCIO — purga de pânico apaga também todos os arquivos baixados em disco
    report.downloads = await downloads.wipeAll();
    // [FEATURE:DOWNLOADS] FIM
  }

  report.vaultRemoved = !hasSecureSession();

  // Só em logout/pânico pedidos pelo usuário; melhor esforço, não bloqueia nem desfaz a purga local
  if (sessionToRevoke) report.remoteRevoked = await revokeRemoteSession(sessionToRevoke);
  return report;
}

// Há login em andamento (janela sandbox, navegador externo ou código de dispositivo pendente)?
function isLoginInProgress() {
  return (
    !!pendingLogin ||
    !!pendingBrowserLogin ||
    !!activeBrowserLogin ||
    !!activeDeviceAuth ||
    !!(activeAuthWindow && !activeAuthWindow.isDestroyed())
  );
}

module.exports = {
  init,
  isLoginInProgress,
  REVOKED_SESSION_MESSAGE,
  SIGNED_OUT_MESSAGE,
  buildFallbackProfile,
  classifyInnertubeError,
  fetchAccountWithInnertube,
  startSecureGoogleLogin,
  startBrowserLogin,
  cancelBrowserLogin,
  startGoogleDeviceLogin,
  cancelDeviceLogin,
  purgeCredentials
};
