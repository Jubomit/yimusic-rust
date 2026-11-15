// Processo principal: inicialização, endurecimento do Electron e janela principal.
// Lógica por área: auth.cjs (login/purga), ipc-guard.cjs + ipc-handlers.cjs (IPC), logging.cjs (Dev Error Log),
// app-env.cjs (modo dev, origens confiáveis), player.cjs, ytmusic.cjs, vault.cjs, lock.cjs.
const { app, BrowserWindow, session, Menu, dialog } = require("electron");
const path = require("path");
const fs = require("fs");
const { loadSecureSession, saveSecureSession } = require("./vault.cjs");
const ytmusic = require("./ytmusic.cjs");
const player = require("./player.cjs");
const lock = require("./lock.cjs");
const { PROD_CSP_HEADER, DEV_CSP } = require("./csp.cjs");
const { isPlayerHost } = require("./security-utils.cjs");
const { IS_DEV, IS_TEST_PROFILE, DEV_URL, CHROME_USER_AGENT, isAppFileUrl, isDevOrigin, openExternalSafe } = require("./app-env.cjs");
const logging = require("./logging.cjs");
const auth = require("./auth.cjs");
const { createIpcGuard } = require("./ipc-guard.cjs");
const { registerIpcHandlers, applyMiniWindowMode } = require("./ipc-handlers.cjs");
const desktop = require("./desktop.cjs");
// [FEATURE:DOWNLOADS] INÍCIO
const downloads = require("./downloads.cjs");
// [FEATURE:DOWNLOADS] FIM

const { writeDevErrorLog } = logging;

let mainWindow = null;
let rendererCrashes = []; // instantes das quedas recentes do renderer (teto de recargas automáticas)
const getMainWindow = () => mainWindow;

ytmusic.init({
  sessionProvider: () => loadSecureSession(),
  // Letras sincronizadas vêm do LRCLIB (serviço externo): o usuário pode desligar
  allowExternalLyrics: () => lock.lyricsExternalEnabled()
});
logging.setWindowProvider(getMainWindow);
logging.installProcessHandlers();
auth.init({ getMainWindow });

// ==========================================
// Configuração Geral e Modo de Execução
// ==========================================

// Produção: sem depuração remota/inspetor (qualquer processo local poderia ler memória e sessão do app)
// Vale também para o Electron não empacotado aberto pelos .bat (sem --dev e sem perfil de teste descartável)
if (!IS_DEV && !IS_TEST_PROFILE) {
  // No Windows o Chromium também lê "-switch" e "/switch", não só "--switch"
  // Também flags de rede/TLS: com proxy próprio e certificado ignorado, os cookies da conta seriam interceptáveis
  const BLOCKED_SWITCHES = [
    "remote-debugging-port",
    "remote-debugging-pipe",
    "js-flags",
    "ignore-certificate-errors",
    "ignore-certificate-errors-spki-list",
    "proxy-server",
    "proxy-pac-url",
    "host-resolver-rules",
    "host-rules",
    "disable-web-security",
    "allow-insecure-localhost"
  ];
  const flagRe = /^(?:--?|\/)(remote-debugging-(port|pipe)|inspect(-brk|-port)?|js-flags|ignore-certificate-errors(-spki-list)?|proxy-server|proxy-pac-url|host-resolver-rules|host-rules|disable-web-security|allow-insecure-localhost)\b/i;
  const debugFlag = process.argv.some((a) => flagRe.test(a));
  if (debugFlag || BLOCKED_SWITCHES.some((s) => app.commandLine.hasSwitch(s))) {
    console.error("[Segurança] Flags de depuração e de rede são recusadas no app instalado.");
    app.exit(1);
  }
}

// Instância única: um segundo processo não pode abrir outra janela sobre o mesmo cofre (só em produção)
const HAS_INSTANCE_LOCK = IS_DEV || app.requestSingleInstanceLock();
if (!HAS_INSTANCE_LOCK) app.quit();
app.on("second-instance", () => desktop.showWindow());

// Configura o User-Agent padrão global do Electron antes da criação de janelas
app.userAgentFallback = CHROME_USER_AGENT;
// [FEATURE:DOWNLOADS] INÍCIO — registra esquema privilegiado yimusic-media:// antes do whenReady
downloads.registerScheme();
// [FEATURE:DOWNLOADS] FIM

// Desabilita recursos de WebAuthentication que disparam o pop-up nativo do Windows de chave de segurança física (USB)
app.commandLine.appendSwitch("disable-features", "WebAuthentication,WebAuthnExtensions,WebAuthenticationUI");

// O player oculto só precisa do áudio: decodificar vídeo na GPU derrubava o processo de GPU a cada troca de faixa
app.commandLine.appendSwitch("disable-accelerated-video-decode");

// Cada faixa é um loadURL no mesmo processo oculto e o V8 adia a coleta das páginas antigas do YouTube Music
// (+~75 MB por troca; 60 trocas = ~4 GB). Com teto de heap o player estabiliza em ~700 MB.
// Vem depois da recusa de --js-flags acima: aquela checagem só barra flags passadas de fora.
app.commandLine.appendSwitch("js-flags", "--max-old-space-size=384");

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
    show: false, // só aparece quando o renderer está pronto (evita flash branco no boot)
    frame: false, // 100% frameless: a TitleBar do React desenha busca e controles de janela
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      webSecurity: true,
      // DevTools só em dev: no app instalado permitiria contornar o bloqueio por PIN pelo console
      devTools: IS_DEV,
      // Sinaliza ao preload que ferramentas de desenvolvimento podem ser expostas
      additionalArguments: IS_DEV ? ["--yimusic-dev"] : IS_TEST_PROFILE ? ["--yimusic-test"] : []
    }
  });

  // Janela só aparece quando o renderer está pronto: evita flash branco no boot
  mainWindow.once("ready-to-show", () => mainWindow.show());

  // Carrega diretamente o build compilado de alta performance ou o servidor local se passado --dev
  const indexPath = path.join(__dirname, "../dist/index.html");

  if (IS_DEV) {
    mainWindow.loadURL(DEV_URL).catch(() => {}); // o did-fail-load abaixo tenta de novo

    // Se o Vite demorar alguns milissegundos a mais na primeira inicialização, tenta reconectar
    mainWindow.webContents.on("did-fail-load", () => {
      setTimeout(() => {
        if (mainWindow && !mainWindow.isDestroyed()) {
          mainWindow.loadURL(DEV_URL).catch(() => {});
        }
      }, 500);
    });
  } else if (fs.existsSync(indexPath)) {
    mainWindow.loadFile(indexPath).catch((err) =>
      writeDevErrorLog({ source: "BACKEND", type: "LoadError", message: `Falha ao abrir a interface: ${err?.message || err}` })
    );
  } else {
    // Instalado sem dist/: nunca cair no localhost (qualquer processo local na porta 5173 desenharia a interface, e a tela de PIN)
    writeDevErrorLog({ source: "BACKEND", type: "LoadError", message: "dist/index.html não encontrado." });
    dialog.showErrorBox("YiMusic", "Arquivos do aplicativo não encontrados. Reinstale o YiMusic.");
    app.quit();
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

  // Alt+R recarrega a interface em dev (o menu padrão do Electron só cobre Ctrl+R)
  if (IS_DEV) {
    mainWindow.webContents.on("before-input-event", (event, input) => {
      if (input.type === "keyDown" && input.alt && input.code === "KeyR") {
        event.preventDefault();
        mainWindow.webContents.reload();
      }
    });
  }

  // Diagnóstico de "piscadas": renderer da interface caindo ou travando (antes não ficava registro)
  mainWindow.webContents.on("render-process-gone", (_e, details) => {
    writeDevErrorLog({ source: "BACKEND", type: "RendererGone", message: `Interface encerrada: ${details?.reason} (código ${details?.exitCode})` });
    if (details?.reason === "clean-exit" || !mainWindow || mainWindow.isDestroyed()) return;
    // Queda logo ao abrir (memória, GPU...) recarregava para sempre: até 3 recargas por minuto
    const now = Date.now();
    rendererCrashes = rendererCrashes.filter((t) => now - t < 60_000);
    if (rendererCrashes.length >= 3) {
      writeDevErrorLog({ source: "BACKEND", type: "RendererCrashLoop", message: "Interface caiu 3 vezes em 1 minuto; sem nova recarga automática." });
      return;
    }
    rendererCrashes.push(now);
    mainWindow.webContents.reload();
  });
  // Botão maximizar/restaurar da TitleBar segue o estado real (duplo clique, Win+↑, Aero Snap...)
  const sendMaximized = () => {
    if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send("window:maximized", mainWindow.isMaximized());
  };
  mainWindow.on("maximize", sendMaximized);
  mainWindow.on("unmaximize", sendMaximized);
  desktop.attachWindow(mainWindow);

  // #67: "Iniciar com o Windows" + "Iniciar minimizado" registra --start-minimized no item de login:
  // a janela nasce minimizada na barra de tarefas (a bandeja segue o "fechar para a bandeja" normal)
  if (process.argv.includes("--start-minimized")) mainWindow.minimize();

  mainWindow.on("unresponsive", () => {
    writeDevErrorLog({ source: "BACKEND", type: "WindowUnresponsive", message: "A interface parou de responder." });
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

// Processo de GPU/utilitário caindo: a janela pisca e a entrada trava por um instante
app.on("child-process-gone", (_event, details) => {
  if (details?.reason === "clean-exit") return;
  writeDevErrorLog({ source: "BACKEND", type: "ChildProcessGone", message: `Processo ${details?.type} encerrado: ${details?.reason} (código ${details?.exitCode})` });
});

// Nenhuma tag <webview> pode ser anexada (evita contornar o sandbox)
app.on("web-contents-created", (_event, contents) => {
  contents.on("will-attach-webview", (event) => event.preventDefault());
});

// Sessão principal: permissões, downloads, CSP e cabeçalhos
function hardenMainSession() {
  // Janela principal (sessão padrão): nenhuma permissão de dispositivo/página é concedida
  // (câmera, microfone, geolocalização, notificações, USB/HID/serial...) e nada é baixado em disco.
  const mainSession = session.defaultSession;
  // Única exceção: copiar texto para a área de transferência (botão "copiar" do código de login), só da janela principal
  const allowPermission = (wc, permission) => {
    if (permission !== "clipboard-sanitized-write" || !wc || !mainWindow || mainWindow.isDestroyed()) return false;
    if (wc !== mainWindow.webContents) return false;
    const url = wc.getURL();
    return isAppFileUrl(url) || isDevOrigin(url);
  };
  mainSession.setPermissionRequestHandler((wc, permission, callback) => callback(allowPermission(wc, permission)));
  mainSession.setPermissionCheckHandler((wc, permission) => allowPermission(wc, permission));
  mainSession.setDevicePermissionHandler(() => false);
  mainSession.on("will-download", (event) => event.preventDefault());
  // [FEATURE:DOWNLOADS] INÍCIO — serve capas salvas localmente para a interface principal (recusado quando bloqueado)
  mainSession.protocol.handle("yimusic-media", (req) => downloads.handleCoverRequest(req));
  // [FEATURE:DOWNLOADS] FIM
  // A página do app é file://: sem filtro ela lia qualquer arquivo do disco (fetch/XHR/<img>). Só dist/
  mainSession.webRequest.onBeforeRequest({ urls: ["file://*/*"] }, (details, callback) =>
    callback({ cancel: !isAppFileUrl(details.url) })
  );

  // CSP também por cabeçalho (cobre o dev server e adiciona frame-ancestors, que <meta> ignora)
  mainSession.webRequest.onHeadersReceived((details, callback) => {
    const csp = isDevOrigin(details.url) ? DEV_CSP : isAppFileUrl(details.url) ? PROD_CSP_HEADER : null;
    if (!csp || details.resourceType !== "mainFrame") return callback({});
    callback({ responseHeaders: { ...details.responseHeaders, "Content-Security-Policy": [csp] } });
  });

  // Mascarar cabeçalhos Sec-Ch-Ua para evitar o bloqueio "Navegador ou app não seguro" da Google
  // (só nas origens da Google: nada mais na sessão precisa disso)
  mainSession.webRequest.onBeforeSendHeaders({ urls: ["*://*.youtube.com/*", "*://*.googleusercontent.com/*", "*://*.ggpht.com/*"] }, (details, callback) => {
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
  mainSession.on("select-webauthn-account", (event, _details, callback) => {
    event.preventDefault();
    if (typeof callback === "function") callback();
  });
}

app.whenReady().then(() => {
  if (!HAS_INSTANCE_LOCK) return;

  // App instalado sem menu padrão (atalhos de DevTools/reload do menu do Electron)
  if (!IS_DEV) Menu.setApplicationMenu(null);

  hardenMainSession();

  lock.init({
    onLockChange: (locked) => {
      if (locked && mainWindow && !mainWindow.isDestroyed()) applyMiniWindowMode(mainWindow, false);
      if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send("security:locked", locked);
      desktop.refresh();
    }
  });

  createMainWindow();

  const { secureHandle, isTrustedSender } = createIpcGuard({ getMainWindow });

  // [FEATURE:DOWNLOADS] INÍCIO — inicializa motor de Downloads Offline
  downloads.init({
    sessionProvider: () => loadSecureSession(),
    getMainWindow,
    userAgent: CHROME_USER_AGENT,
    ytmusic,
    isLocked: () => lock.isLocked(),
    // Faixa carregada no player agora: a cota de espaço (#53) nunca a remove
    nowPlayingId: () => player.nowPlayingId(),
    onError: (err) => writeDevErrorLog({ source: "BACKEND", type: "DownloadError", message: err?.message || String(err) })
  });
  // [FEATURE:DOWNLOADS] FIM
  // Player: janela oculta do YouTube Music
  player.init({
    sessionProvider: () => loadSecureSession(),
    // Grava de volta os cookies que o Google rotacionou na página do player (senão a sessão expira)
    saveSession: (cookie) => saveSecureSession(cookie),
    getMainWindow,
    isAllowedUrl: isPlayerHost,
    // [FEATURE:DOWNLOADS] INÍCIO — conecta reprodução local híbrida ao motor do player
    resolveOfflineUrl: (id) => downloads.getOfflinePlayerUrl(id),
    handlePlayerMediaRequest: (req) => downloads.handlePlayerMediaRequest(req),
    // [FEATURE:DOWNLOADS] FIM
    userAgent: CHROME_USER_AGENT,
    isDev: IS_DEV,
    // Só em dev: YIMUSIC_SHOW_PLAYER=1 mostra a janela do player para depurar
    showWindow: IS_DEV && process.env.YIMUSIC_SHOW_PLAYER === "1",
    // Teclas de mídia / painel de mídia do Windows chegam à página oculta: o app decide o que fazer
    onMediaAction: (action) => desktop.mediaAction(action),
    onError: (err) => writeDevErrorLog({ source: "BACKEND", type: "PlayerError", message: err?.message || String(err) })
  });

  registerIpcHandlers({ secureHandle, isTrustedSender, getMainWindow });
  // Bandeja, miniatura da barra de tarefas e fechar para a bandeja
  desktop.init({
    getMainWindow,
    isTrustedSender,
    isLocked: () => lock.isLocked(),
    onError: (err) => writeDevErrorLog({ source: "BACKEND", type: "DesktopError", message: err?.message || String(err) })
  });
  // Dev Error Log (somente modo dev; ausente em produção)
  logging.registerDevLogIpc({ secureHandle, isTrustedSender });

  app.on("activate", () => {
    if (BrowserWindow.getAllWindows().length === 0) createMainWindow();
  });
}).catch((err) => {
  // Falha na inicialização: sem isso o app ficaria vivo, sem janela
  console.error("[Boot] Falha ao iniciar o app:", err?.message);
  app.exit(1);
});

app.on("before-quit", () => {
  auth.cancelBrowserLogin();
  player.destroy();
  desktop.destroy();
  // [FEATURE:DOWNLOADS] INÍCIO
  downloads.stopWorker();
  // [FEATURE:DOWNLOADS] FIM
});

app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});
