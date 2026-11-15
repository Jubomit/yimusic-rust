// Canais IPC do app (referência completa em docs/IPC_REFERENCE.md).
// Toda entrada vinda do renderer é tratada como não confiável e validada aqui.
const { app, ipcMain, screen } = require("electron");
const {
  saveSecureSession,
  loadSecureSession,
  hasSecureSession,
  isEncryptionAvailable,
  looksLikeAuthenticatedSession,
  vaultLoadFailed
} = require("./vault.cjs");
const ytmusic = require("./ytmusic.cjs");
const player = require("./player.cjs");
const lock = require("./lock.cjs");
const { coverColors } = require("./cover-color.cjs");
const {
  isVideoId,
  isBrowseId,
  isSetVideoId,
  isChannelId,
  cleanText,
  sanitizeEq,
  sanitizePreamp,
  sanitizeVolume,
  sanitizeSeek,
  redactSecrets,
  createRateLimiter,
  isCoverUrl,
  parseCookieString,
  parseCookieHeader,
  sanitizeDownloadTrack // [FEATURE:DOWNLOADS]
} = require("./security-utils.cjs");
const { IS_DEV, openExternalSafe } = require("./app-env.cjs");
const { writeDevErrorLog } = require("./logging.cjs");
const { rateLimitFor } = require("./ipc-guard.cjs");
const auth = require("./auth.cjs");
const { isGuestLibraryError } = require("./account-utils.cjs");
// [FEATURE:DOWNLOADS] INÍCIO
const downloads = require("./downloads.cjs");
// [FEATURE:DOWNLOADS] FIM
// Sistema (#67/#78): item de login do Windows e notificação nativa de faixa (lógica em desktop.cjs)
const desktop = require("./desktop.cjs");

// ==========================================
// Controles de Janela (sem lock nem taxa: ações inofensivas, só da janela principal)
// ==========================================
// Estado do Mini-Player flutuante nativo (janela compacta alwaysOnTop)
const MINI_W = 368;
const MINI_H = 166;
const NORMAL_MIN_W = 1024;
const NORMAL_MIN_H = 680;
const miniState = { active: false, normalBounds: null, wasMaximized: false, miniPos: null };

function applyMiniWindowMode(w, enable) {
  if (!w || w.isDestroyed()) return false;
  if (enable) {
    if (lock.isLocked()) return false;
    if (!miniState.active) {
      miniState.wasMaximized = w.isMaximized();
      miniState.normalBounds = w.getNormalBounds();
      if (miniState.wasMaximized) w.unmaximize();
      const area = screen.getDisplayMatching(miniState.normalBounds).workArea;
      let x = area.x + area.width - MINI_W - 24;
      let y = area.y + area.height - MINI_H - 24;
      if (miniState.miniPos) {
        const d = screen.getDisplayNearestPoint(miniState.miniPos).workArea;
        x = Math.max(d.x, Math.min(miniState.miniPos.x, d.x + d.width - MINI_W));
        y = Math.max(d.y, Math.min(miniState.miniPos.y, d.y + d.height - MINI_H));
      }
      w.setMinimumSize(320, 150);
      w.setBounds({ x, y, width: MINI_W, height: MINI_H });
      w.setResizable(false);
      w.setAlwaysOnTop(true, "floating");
      miniState.active = true;
    }
    return true;
  }
  if (miniState.active) {
    const cur = w.getBounds();
    miniState.miniPos = { x: cur.x, y: cur.y };
    w.setAlwaysOnTop(false);
    w.setResizable(true);
    w.setMinimumSize(NORMAL_MIN_W, NORMAL_MIN_H);
    if (miniState.normalBounds) w.setBounds(miniState.normalBounds);
    if (miniState.wasMaximized) w.maximize();
    miniState.active = false;
  }
  return false;
}

function registerWindowControls({ isTrustedSender, getMainWindow }) {
  const withWindow = (fn) => (event) => {
    const mainWindow = getMainWindow();
    if (isTrustedSender(event) && mainWindow && !mainWindow.isDestroyed()) fn(mainWindow);
  };
  ipcMain.on("window-minimize", withWindow((w) => w.minimize()));
  ipcMain.on("window-maximize", withWindow((w) => {
    if (miniState.active) return;
    if (w.isMaximized()) w.unmaximize();
    else w.maximize();
  }));
  ipcMain.on("window-close", withWindow((w) => w.close()));
  ipcMain.handle("window-is-maximized", (event) => {
    const mainWindow = getMainWindow();
    return isTrustedSender(event) && !!mainWindow && !mainWindow.isDestroyed() && mainWindow.isMaximized();
  });
  ipcMain.handle("window-set-mini", (event, enable) => {
    const mainWindow = getMainWindow();
    if (!isTrustedSender(event) || !mainWindow || mainWindow.isDestroyed()) return false;
    return applyMiniWindowMode(mainWindow, enable === true);
  });
}

// ==========================================
// Autenticação Segura
// ==========================================
// Veredito "revogada" de uma consulta antiga não vale se o cofre mudou (login novo) ou há login em andamento
const staleVerdict = (checkedCookie) => loadSecureSession() !== checkedCookie || auth.isLoginInProgress();

// Biblioteca de visitante no meio do uso = o Google derrubou a sessão (sem 401). Um erro só não basta
// (derrubaria conta válida): reconfere o perfil inteiro; consultas simultâneas dividem a mesma checagem.
let signedOutCheck = null;
function confirmSignedOut() {
  if (signedOutCheck) return signedOutCheck;
  const cookie = loadSecureSession();
  if (typeof cookie !== "string") return Promise.resolve(false);
  signedOutCheck = auth
    .fetchAccountWithInnertube(cookie)
    .then((r) => r.status === "signed-out" && !staleVerdict(cookie))
    .catch(() => false)
    .finally(() => {
      signedOutCheck = null;
    });
  return signedOutCheck;
}

function registerAuthHandlers({ secureHandle }) {
  // Verificar se há uma conta já salva no cofre ao iniciar
  secureHandle("auth:get-account", async () => {
    // Isento do bloqueio só para o app saber se há sessão: bloqueado não devolve perfil nem consulta
    // o Google (nem purga por "revogada"); o renderer verifica de novo ao desbloquear
    if (lock.isLocked()) return { isConnected: false, reason: "app-locked" };
    const savedCookie = loadSecureSession();
    if (!savedCookie) {
      // Cofre existe mas o DPAPI está indisponível: não desconectar à força
      if (hasSecureSession() && !isEncryptionAvailable()) {
        return { isConnected: false, reason: "locked" };
      }
      // Cofre existe mas não abriu (disco/arquivo corrompido/chave trocada): não é "sem sessão", não desloga
      if (hasSecureSession() && vaultLoadFailed()) {
        return { isConnected: false, reason: "vault-unreadable" };
      }
      return { isConnected: false, reason: "no-session" };
    }

    let result = await auth.fetchAccountWithInnertube(savedCookie);
    if (result.status === "revoked") {
      // 401 isolado pode ser transitório (rate limit/verificação): confirma de novo antes de apagar o cofre
      await new Promise((r) => setTimeout(r, 1500));
      if (!staleVerdict(savedCookie)) result = await auth.fetchAccountWithInnertube(savedCookie);
    }
    if (result.status === "ok") {
      return { isConnected: true, account: result.account };
    }
    if (result.status === "revoked") {
      // A consulta levou segundos: só purga se o cofre ainda é a sessão consultada e nenhum login novo começou
      if (!staleVerdict(savedCookie)) await auth.purgeCredentials({ full: false });
      return { isConnected: false, reason: "revoked", message: auth.REVOKED_SESSION_MESSAGE };
    }
    if (result.status === "signed-out") {
      // Sem purga: o cofre fica até o novo login substituí-lo
      return { isConnected: false, reason: "signed-out", message: auth.SIGNED_OUT_MESSAGE };
    }
    // offline / erro temporário: mantém a sessão e o perfil local
    return { isConnected: false, reason: result.status };
  });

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
  secureHandle("auth:logout", async () => {
    const report = await auth.purgeCredentials({ full: false, revoke: true });
    return { success: report.vaultRemoved, report };
  });

  // Purga de Emergência (Panic Purge)
  secureHandle("auth:panic-purge", async () => {
    const report = await auth.purgeCredentials({ full: true, revoke: true });
    // Só console: gravar no arquivo recriaria o log que a purga acabou de destruir
    console.warn("[PanicPurge] Purga de emergência executada: cofre destruído e sessões limpas.");
    return { success: report.vaultRemoved, report };
  });

  // Sincronizar biblioteca manualmente (com auditoria de validade da sessão)
  secureHandle("auth:sync-library", async () => {
    const savedCookie = loadSecureSession();
    if (!savedCookie) {
      return { success: false, error: "Nenhuma sessão ativa encontrada" };
    }
    const result = await auth.fetchAccountWithInnertube(savedCookie);
    if (result.status === "ok") {
      return { success: true, account: result.account };
    }
    if (result.status === "revoked") {
      // Não purga aqui: um 401 isolado pode ser transitório. O auth:get-account confirma e purga.
      return { success: false, revoked: true, error: auth.REVOKED_SESSION_MESSAGE };
    }
    if (result.status === "signed-out") {
      return { success: false, signedOut: true, error: auth.SIGNED_OUT_MESSAGE };
    }
    if (result.status === "offline") {
      return { success: false, offline: true, error: "Sem conexão com os servidores do YouTube. Tente novamente em instantes." };
    }
    return { success: false, error: "Não foi possível sincronizar agora." };
  });

  // Fluxo de Login Oficial da Google via Navegador Padrão do Sistema (RFC 8252 / Google Device Flow)
  secureHandle("auth:start-device-login", async () => auth.startGoogleDeviceLogin());
  secureHandle("auth:cancel-device-login", async () => {
    auth.cancelDeviceLogin();
    return { success: true };
  });

  // Redireciona auth:google-login para o Device Flow oficial
  secureHandle("auth:google-login", async () => auth.startGoogleDeviceLogin());
  secureHandle("auth:google-sandbox-login", async () => auth.startSecureGoogleLogin());
  // Login automático pelo navegador padrão (Chromium) com captura via CDP
  secureHandle("auth:browser-login", async () => auth.startBrowserLogin());
  secureHandle("auth:cancel-browser-login", async () => {
    auth.cancelBrowserLogin();
    return { success: true };
  });

  // Importação manual de cookie — fallback quando o Google recusa a janela sandbox.
  // O cookie é validado antes de substituir o cofre: um cookie inválido não derruba a sessão atual.
  const importCookie = async (_event, cookieString) => {
    if (!cookieString || typeof cookieString !== "string") {
      return { success: false, error: "O cookie fornecido está vazio ou é inválido." };
    }
    // Aceita o cabeçalho inteiro ("Cookie: ...") ou só a linha de cookies e normaliza os pares
    const headerLine = parseCookieHeader(cookieString);
    const trimmedCookie = parseCookieString(headerLine)
      .map((p) => `${p.name}=${p.value}`)
      .join("; ");
    if (trimmedCookie.length < 10 || !looksLikeAuthenticatedSession(trimmedCookie)) {
      return { success: false, error: "O cookie não contém tokens de autenticação (SAPISID/SID)." };
    }

    const result = await auth.fetchAccountWithInnertube(trimmedCookie, { strict: true });
    if (result.status === "offline") {
      return { success: false, error: "Sem conexão para validar o cookie. Verifique a internet e tente de novo." };
    }
    if (result.status !== "ok") {
      return { success: false, error: "O Google não confirmou este cookie (sessão expirada ou inválida)." };
    }

    try {
      saveSecureSession(trimmedCookie);
    } catch (err) {
      return { success: false, error: "Não foi possível selar a sessão no cofre DPAPI: " + err.message };
    }
    return { success: true, account: result.account || auth.buildFallbackProfile() };
  };
  secureHandle("auth:import-cookie", importCookie);
  // Compatibilidade com o canal antigo de desenvolvimento
  if (IS_DEV) secureHandle("auth:dev-login-with-cookie", importCookie);
}

// ==========================================
// YouTube Music (dados reais via Innertube)
// ==========================================
function registerYtmHandlers({ secureHandle }) {
  const ytmHandle = (channel, fn) => {
    secureHandle(channel, async (_event, arg) => {
      try {
        return { success: true, data: await fn(arg) };
      } catch (err) {
        const status = auth.classifyInnertubeError(err);
        console.warn(`[YTM] ${channel}:`, redactSecrets(err?.message));
        if (err?.needsCookie) return { success: false, needsCookie: true, error: err.message };
        if (isGuestLibraryError(err) && (await confirmSignedOut())) {
          return { success: false, signedOut: true, error: auth.SIGNED_OUT_MESSAGE };
        }
        // Entrada recusada pela validação: não é falha do YouTube (nem vai para o log de erros)
        if (err?.invalidInput) return { success: false, invalid: true, error: err.message };
        if (err?.duplicate) {
          return { success: false, duplicate: true, version: !!err.version, existingTitle: err.existingTitle || "", error: err.message };
        }
        writeDevErrorLog({ source: "BACKEND", type: "YtmError", message: `${channel}: ${err?.message || String(err)}\n${String(err?.stack || "").split("\n").slice(1, 6).join("\n")}` });
        return {
          success: false,
          offline: status === "offline",
          revoked: status === "revoked",
          error:
            status === "offline"
              ? "Sem conexão com o YouTube Music."
              : status === "revoked"
                ? auth.REVOKED_SESSION_MESSAGE
                : "Não foi possível carregar os dados do YouTube Music."
        };
      }
    });
  };
  // Validação estrita de entrada: o renderer é tratado como não confiável
  const invalid = () => {
    throw Object.assign(new Error("Parâmetro inválido."), { invalidInput: true });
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
  ytmHandle("ytm:artist", (id) => (isChannelId(id) ? ytmusic.artist(id) : invalid()));
  ytmHandle("ytm:album", (id) => ytmusic.album(needBrowseId(id)));
  ytmHandle("ytm:related", (id) => ytmusic.related(needVideoId(id)));
  ytmHandle("ytm:like", (a) => ytmusic.setLike({ id: needVideoId(a?.id), like: a?.like === true }));
  ytmHandle("ytm:playlist-add", (a) =>
    ytmusic.addToPlaylist({ playlistId: needBrowseId(a?.playlistId), videoId: needVideoId(a?.videoId), force: a?.force === true })
  );
  ytmHandle("ytm:playlist-remove", (a) => {
    // setVideoId opcional (sem ele sai a última cópia); presente e malformado é recusado
    const setVideoId = a?.setVideoId == null ? undefined : isSetVideoId(a.setVideoId) ? a.setVideoId : invalid();
    return ytmusic.removeFromPlaylist({ playlistId: needBrowseId(a?.playlistId), videoId: needVideoId(a?.videoId), setVideoId });
  });
  ytmHandle("ytm:playlist-replace", (a) =>
    ytmusic.replaceInPlaylist({
      playlistId: needBrowseId(a?.playlistId),
      oldVideoId: needVideoId(a?.oldVideoId),
      oldSetVideoId: a?.oldSetVideoId == null ? undefined : isSetVideoId(a.oldSetVideoId) ? a.oldSetVideoId : invalid(),
      newVideoId: needVideoId(a?.newVideoId),
      force: a?.force === true
    })
  );
  ytmHandle("ytm:playlist-dedupe", (a) => ytmusic.removeDuplicates({ playlistId: needBrowseId(a?.playlistId) }));
  ytmHandle("ytm:playlist-update", (a) => {
    const playlistId = needBrowseId(a?.playlistId);
    const hasTitle = a?.title !== undefined;
    const hasDesc = a?.description !== undefined;
    if (!hasTitle && !hasDesc) return invalid();
    const title = hasTitle ? cleanText(a.title, 150) || invalid() : undefined;
    const description = hasDesc ? (typeof a.description === "string" ? cleanText(a.description, 1000) : invalid()) : undefined;
    return ytmusic.updatePlaylist({ playlistId, title, description });
  });
  ytmHandle("ytm:playlist-delete", (a) => ytmusic.deletePlaylist({ playlistId: needBrowseId(a?.playlistId) }));
  ytmHandle("ytm:playlist-create", (a) => {
    const title = cleanText(a?.title, 150);
    if (!title) return invalid();
    if (Array.isArray(a?.videoIds)) {
      if (a.videoIds.length === 0 || a.videoIds.length > 200 || !a.videoIds.every(isVideoId)) return invalid();
      return ytmusic.createPlaylist({ title, videoIds: a.videoIds });
    }
    return ytmusic.createPlaylist({ title, videoId: needVideoId(a?.videoId) });
  });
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
}

// ==========================================
// Player (janela oculta do YouTube Music)
// ==========================================
function registerPlayerHandlers({ secureHandle, isTrustedSender }) {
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
  // allowLocked: pausar, volume e EQ não expõem dados e precisam valer com o app bloqueado (timer de desligar,
  // volume salvo enviado na abertura bloqueada); play/seek continuam recusados
  const playerSend = (channel, fn, { allowLocked = false } = {}) => {
    // Limite de taxa vem da tabela de ipc-guard.cjs (canais novos precisam de entrada lá);
    // os canais antigos, sem entrada, ficam com o padrão 200/s
    const [max, windowMs] = rateLimitFor(channel) || [200, 1000];
    const allow = createRateLimiter({ max, windowMs });
    ipcMain.on(channel, (event, arg) => {
      if (!isTrustedSender(event) || (!allowLocked && lock.isLocked()) || !allow()) return;
      fn(arg);
    });
  };
  playerSend("player:play", () => player.command("play"));
  playerSend("player:pause", () => player.command("pause"), { allowLocked: true });
  playerSend("player:seek", (s) => {
    const seconds = sanitizeSeek(s);
    if (seconds !== null) player.command("seek", seconds);
  });
  playerSend("player:volume", (v) => {
    const volume = sanitizeVolume(v);
    if (volume !== null) player.command("volume", volume);
  }, { allowLocked: true });
  playerSend("player:eq", (gains) => {
    const eq = sanitizeEq(gains);
    if (eq) player.command("eq", eq);
  }, { allowLocked: true });
  playerSend("player:preamp", (db) => {
    const preamp = sanitizePreamp(db);
    if (preamp !== null) player.command("preamp", preamp);
  }, { allowLocked: true });
  playerSend("player:normalize", (on) => {
    if (typeof on === "boolean") player.command("normalize", on);
  }, { allowLocked: true });
  // Velocidade de reprodução: aceita qualquer número finito, o main limita a 0.5×–2×
  playerSend("player:set-rate", (v) => {
    const rate = Number(v);
    if (Number.isFinite(rate)) player.command("rate", rate);
  }, { allowLocked: true });
  // Compressor de áudio (depois do EQ, antes da normalização)
  playerSend("player:set-compressor", (on) => {
    if (typeof on === "boolean") player.command("compressor", on);
  }, { allowLocked: true });
  playerSend("player:preload", (id) => {
    if (id === "" || id === null || isVideoId(id)) player.preload(id || "");
  });
}

// ==========================================
// Segurança local (PIN, bloqueio automático, privacidade) e links externos
// ==========================================
function registerSecurityHandlers({ secureHandle }) {
  const secHandle = (channel, fn) => secureHandle(channel, (_event, arg) => fn(arg));
  secHandle("security:get-state", () => lock.getState());
  secHandle("security:lock", () => lock.lock());
  secHandle("security:unlock", (pin) => lock.unlock(typeof pin === "string" ? pin : ""));
  secHandle("security:set-pin", (a) => lock.setPin({ pin: a?.pin, currentPin: a?.currentPin }));
  secHandle("security:remove-pin", (a) => lock.removePin({ currentPin: a?.currentPin }));
  secHandle("security:set-autolock", (a) =>
    lock.setAutoLock(Number(a?.minutes), typeof a?.currentPin === "string" ? a.currentPin : "")
  );
  secHandle("security:retry-load", () => lock.retryLoad());
  secHandle("security:set-lyrics-external", (enabled) => lock.setLyricsExternal(enabled === true));

  // Versão do app (Configurações → Sobre)
  secureHandle("app:get-version", () => ({ version: app.getVersion() }));

  // Abrir links externos no navegador padrão do sistema (Chrome, Edge, etc.)
  secureHandle("open-external", async (_event, url) => {
    if (typeof url === "string" && url.length <= 2048 && openExternalSafe(url)) {
      return { success: true };
    }
    return { success: false, error: "URL inválida ou host não permitido" };
  });
}

// [FEATURE:DOWNLOADS] INÍCIO — canais IPC da aba Downloads Offline
function registerDownloadHandlers({ secureHandle }) {
  secureHandle("downloads:list", async () => ({ success: true, data: downloads.getState() }));
  secureHandle("downloads:add", async (_event, payload) => {
    const rawList = Array.isArray(payload) ? payload : payload ? [payload] : [];
    if (rawList.length === 0 || rawList.length > 200) {
      return { success: false, error: "Lista de faixas inválida." };
    }
    const cleanList = rawList.map(sanitizeDownloadTrack).filter(Boolean);
    if (cleanList.length === 0) return { success: false, invalid: true, error: "Parâmetro inválido." };
    const res = downloads.enqueue(cleanList);
    return { success: true, data: res };
  });
  secureHandle("downloads:remove", async (_event, id) => {
    if (!isVideoId(id)) return { success: false, error: "Faixa inválida." };
    return { success: true, data: downloads.remove(id) };
  });
  secureHandle("downloads:cancel", async (_event, id) => {
    if (id !== "all" && !isVideoId(id)) return { success: false, error: "Parâmetro inválido." };
    return { success: true, data: downloads.cancel(id) };
  });
  secureHandle("downloads:clear", async () => ({ success: true, data: downloads.clearAll() }));
  secureHandle("downloads:lyrics", async (_event, id) => {
    if (!isVideoId(id)) return { success: false, error: "Faixa inválida." };
    return { success: true, data: downloads.getLyrics(id) };
  });
  // #16 (Fase 4): exporta a letra da faixa (.lrc sincronizada ou .txt) para arquivo escolhido
  // pelo usuário no diálogo de salvar (downloads.exportLyrics valida a entrada e o offset)
  secureHandle("downloads:export-lyrics", async (_event, payload) => {
    const p = payload && typeof payload === "object" ? payload : {};
    if (!isVideoId(p.videoId)) return { success: false, error: "Faixa inválida." };
    return { success: true, data: await downloads.exportLyrics(p) };
  });
  // #53 (Fase 11): define a cota em GB (0 = ilimitado); mesma validação do setQuotaGB (0–1024)
  secureHandle("downloads:set-quota", async (_event, value) => {
    const n = Number(value);
    if (!Number.isFinite(n) || n < 0 || n > 1024) return { success: false, error: "Parâmetro inválido." };
    return { success: true, data: { applied: downloads.setQuotaGB(Math.floor(n)) } };
  });
}
// [FEATURE:DOWNLOADS] FIM

// ==========================================
// Sistema: iniciar com o Windows (#67) e notificação nativa de faixa (#78)
// A lógica vive em desktop.cjs (bandeja, miniatura, registro); aqui só o registro dos canais.
// ==========================================
function registerSystemHandlers({ secureHandle }) {
  // #67: consulta e grava o item de login do registro ("Iniciar com o Windows" + "Iniciar minimizado")
  secureHandle("settings:get-login-item", async () => desktop.getLoginItem());
  secureHandle("settings:set-login-item", async (_event, arg) => {
    const p = arg && typeof arg === "object" ? arg : {};
    return desktop.setLoginItem({ enabled: p.enabled === true, minimized: p.minimized === true });
  });
  // #78: o renderer empurra a faixa nova (título/artista/capa); a exibição é decisão do desktop
  secureHandle("desktop:notify-track", async (_event, arg) => {
    const t = arg && typeof arg === "object" ? arg : {};
    desktop.notifyTrack({ title: cleanText(t?.title, 120), artist: cleanText(t?.artist, 120), cover: t?.cover });
    return { success: true };
  });
}

function registerIpcHandlers(ctx) {
  registerWindowControls(ctx);
  registerAuthHandlers(ctx);
  registerYtmHandlers(ctx);
  registerPlayerHandlers(ctx);
  registerSecurityHandlers(ctx);
  // [FEATURE:DOWNLOADS] INÍCIO
  registerDownloadHandlers(ctx);
  // [FEATURE:DOWNLOADS] FIM
  registerSystemHandlers(ctx);
}

module.exports = { registerIpcHandlers, applyMiniWindowMode };
