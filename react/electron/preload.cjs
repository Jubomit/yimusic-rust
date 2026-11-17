const { contextBridge, ipcRenderer } = require("electron");

// Ferramentas de desenvolvimento só existem quando o processo principal roda com --dev
const IS_DEV = Array.isArray(process?.argv) && process.argv.includes("--yimusic-dev");

// Expõe APIs seguras e de alto nível para o frontend React.
// Nenhum método retorna cookies, tokens ou chaves: o React só recebe o perfil público.
const api = {
  isElectron: true,
  // Autenticação Segura
  loginGoogle: () => ipcRenderer.invoke("auth:google-login"),
  loginGoogleSandbox: () => ipcRenderer.invoke("auth:google-sandbox-login"),
  loginGoogleBrowser: () => ipcRenderer.invoke("auth:browser-login"),
  cancelBrowserLogin: () => ipcRenderer.invoke("auth:cancel-browser-login"),
  onBrowserLoginProgress: (callback) => {
    const handler = (_event, step) => callback(step);
    ipcRenderer.on("auth:browser-login-progress", handler);
    return () => ipcRenderer.removeListener("auth:browser-login-progress", handler);
  },
  startDeviceLogin: () => ipcRenderer.invoke("auth:start-device-login"),
  cancelDeviceLogin: () => ipcRenderer.invoke("auth:cancel-device-login"),
  onDeviceCode: (callback) => {
    const handler = (_event, data) => callback(data);
    ipcRenderer.on("auth:device-code-received", handler);
    return () => ipcRenderer.removeListener("auth:device-code-received", handler);
  },
  onDeviceLoginSuccess: (callback) => {
    const handler = (_event, account) => callback(account);
    ipcRenderer.on("auth:device-login-success", handler);
    return () => ipcRenderer.removeListener("auth:device-login-success", handler);
  },
  onDeviceLoginError: (callback) => {
    const handler = (_event, error) => callback(error);
    ipcRenderer.on("auth:device-login-error", handler);
    return () => ipcRenderer.removeListener("auth:device-login-error", handler);
  },
  logout: () => ipcRenderer.invoke("auth:logout"),
  panicPurge: () => ipcRenderer.invoke("auth:panic-purge"),
  getAccount: () => ipcRenderer.invoke("auth:get-account"),
  syncLibrary: () => ipcRenderer.invoke("auth:sync-library"),
  // Fallback quando o Google recusa a janela sandbox: importa o cabeçalho Cookie do navegador
  importCookie: (cookie) => ipcRenderer.invoke("auth:import-cookie", cookie),
  getSecurityStatus: () => ipcRenderer.invoke("auth:security-status"),
  // YouTube Music (dados públicos já normalizados; sem tokens)
  ytm: {
    search: (q) => ipcRenderer.invoke("ytm:search", q),
    home: () => ipcRenderer.invoke("ytm:home"),
    library: () => ipcRenderer.invoke("ytm:library"),
    liked: () => ipcRenderer.invoke("ytm:liked"),
    playlist: (id) => ipcRenderer.invoke("ytm:playlist", id),
    album: (id) => ipcRenderer.invoke("ytm:album", id),
    artist: (id) => ipcRenderer.invoke("ytm:artist", id),
    related: (id) => ipcRenderer.invoke("ytm:related", id),
    like: (id, like) => ipcRenderer.invoke("ytm:like", { id, like }),
    addToPlaylist: (playlistId, videoId, force) => ipcRenderer.invoke("ytm:playlist-add", { playlistId, videoId, force }),
    removeFromPlaylist: (playlistId, videoId, setVideoId) =>
      ipcRenderer.invoke("ytm:playlist-remove", { playlistId, videoId, setVideoId }),
    replaceInPlaylist: (playlistId, oldVideoId, oldSetVideoId, newVideoId, force) =>
      ipcRenderer.invoke("ytm:playlist-replace", { playlistId, oldVideoId, oldSetVideoId, newVideoId, force }),
    removeDuplicates: (playlistId) => ipcRenderer.invoke("ytm:playlist-dedupe", { playlistId }),
    updatePlaylist: (playlistId, fields) => ipcRenderer.invoke("ytm:playlist-update", { playlistId, ...fields }),
    deletePlaylist: (playlistId) => ipcRenderer.invoke("ytm:playlist-delete", { playlistId }),
    createPlaylist: (title, videoIdOrIds) =>
      ipcRenderer.invoke(
        "ytm:playlist-create",
        Array.isArray(videoIdOrIds) ? { title, videoIds: videoIdOrIds } : { title, videoId: videoIdOrIds }
      ),
    lyrics: (track) => ipcRenderer.invoke("ytm:lyrics", track),
    coverColor: (url) => ipcRenderer.invoke("ytm:cover-color", url)
  },
  // Player (motor de reprodução: janela oculta do YouTube Music, controlada pelo processo principal)
  player: {
    load: (id, autoplay) => ipcRenderer.invoke("player:load", { id, autoplay }),
    play: () => ipcRenderer.send("player:play"),
    pause: () => ipcRenderer.send("player:pause"),
    seek: (seconds) => ipcRenderer.send("player:seek", seconds),
    setVolume: (volume) => ipcRenderer.send("player:volume", volume),
    setEq: (gains) => ipcRenderer.send("player:eq", gains),
    setPreamp: (db) => ipcRenderer.send("player:preamp", db),
    setNormalize: (on) => ipcRenderer.send("player:normalize", on === true),
    setRate: (rate) => ipcRenderer.send("player:set-rate", rate),
    setCompressor: (on) => ipcRenderer.send("player:set-compressor", on === true),
    preload: (id) => ipcRenderer.send("player:preload", id),
    onState: (callback) => {
      const handler = (_event, state) => callback(state);
      ipcRenderer.on("player:state", handler);
      return () => ipcRenderer.removeListener("player:state", handler);
    },
    onSpectrum: (callback) => {
      const handler = (_event, data) => callback(data);
      ipcRenderer.on("player:spectrum", handler);
      return () => ipcRenderer.removeListener("player:spectrum", handler);
    }
  },
  // Segurança local: PIN, bloqueio automático e privacidade (o PIN nunca é guardado no renderer)
  security: {
    getState: () => ipcRenderer.invoke("security:get-state"),
    lock: () => ipcRenderer.invoke("security:lock"),
    unlock: (pin) => ipcRenderer.invoke("security:unlock", pin),
    setPin: (pin, currentPin) => ipcRenderer.invoke("security:set-pin", { pin, currentPin }),
    removePin: (currentPin) => ipcRenderer.invoke("security:remove-pin", { currentPin }),
    setAutoLock: (minutes, currentPin) => ipcRenderer.invoke("security:set-autolock", { minutes, currentPin }),
    retryLoad: () => ipcRenderer.invoke("security:retry-load"),
    setLyricsExternal: (enabled) => ipcRenderer.invoke("security:set-lyrics-external", enabled),
    onLockChange: (callback) => {
      const handler = (_event, locked) => callback(locked === true);
      ipcRenderer.on("security:locked", handler);
      return () => ipcRenderer.removeListener("security:locked", handler);
    }
  },
  // [FEATURE:DOWNLOADS] INÍCIO — API segura de Downloads Offline
  downloads: {
    list: () => ipcRenderer.invoke("downloads:list"),
    add: (tracks) => ipcRenderer.invoke("downloads:add", tracks),
    remove: (id) => ipcRenderer.invoke("downloads:remove", id),
    cancel: (id) => ipcRenderer.invoke("downloads:cancel", id),
    clear: () => ipcRenderer.invoke("downloads:clear"),
    lyrics: (id) => ipcRenderer.invoke("downloads:lyrics", id),
    exportLyrics: (payload) => ipcRenderer.invoke("downloads:export-lyrics", payload),
    // #53 (Fase 11): cota de espaço dos downloads em GB (0 = ilimitado)
    setQuota: (gb) => ipcRenderer.invoke("downloads:set-quota", gb),
    onState: (callback) => {
      const handler = (_event, state) => callback(state);
      ipcRenderer.on("downloads:state", handler);
      return () => ipcRenderer.removeListener("downloads:state", handler);
    }
  },
  // [FEATURE:DOWNLOADS] FIM
  // Utilitários
  openExternal: (url) => ipcRenderer.invoke("open-external", url),
  getAppVersion: () => ipcRenderer.invoke("app:get-version"),
  // Integração com o Windows: bandeja, miniatura da barra de tarefas, teclas de mídia
  desktop: {
    setPlayback: (state) => ipcRenderer.send("desktop:playback", state),
    setPrefs: (prefs) => ipcRenderer.send("desktop:prefs", prefs),
    // #67: item de inicialização do Windows ("Iniciar com o Windows" + "Iniciar minimizado")
    getLoginItem: () => ipcRenderer.invoke("settings:get-login-item"),
    setLoginItem: (enabled, minimized) =>
      ipcRenderer.invoke("settings:set-login-item", { enabled: enabled === true, minimized: minimized === true }),
    // #78: notificação nativa de troca de faixa (o main decide se mostra: só com a janela desfocada)
    notifyTrack: (track) => ipcRenderer.invoke("desktop:notify-track", track),
    onMediaAction: (callback) => {
      const handler = (_event, action) => callback(action);
      ipcRenderer.on("desktop:media-action", handler);
      return () => ipcRenderer.removeListener("desktop:media-action", handler);
    }
  },
  // Controles de Janela do Windows 11
  minimize: () => ipcRenderer.send("window-minimize"),
  maximize: () => ipcRenderer.send("window-maximize"),
  close: () => ipcRenderer.send("window-close"),
  isMaximized: () => ipcRenderer.invoke("window-is-maximized"),
  setMiniMode: (enabled) => ipcRenderer.invoke("window-set-mini", enabled === true),
  onMaximizedChange: (callback) => {
    const handler = (_event, maximized) => callback(maximized === true);
    ipcRenderer.on("window:maximized", handler);
    return () => ipcRenderer.removeListener("window:maximized", handler);
  }
};

// [SOMENTE DESENVOLVIMENTO] Dev Error Log e importação manual de cookie (React → Main).
// Ausentes no build de produção (o main também não registra esses canais).
if (IS_DEV) {
  Object.assign(api, {
    onDevError: (callback) => {
      const handler = (_event, error) => callback(error);
      ipcRenderer.on("dev-error-event", handler);
      return () => ipcRenderer.removeListener("dev-error-event", handler);
    },
    sendDevError: (error) => ipcRenderer.send("dev-error-from-frontend", error),
    testBackendError: (msg) => ipcRenderer.invoke("dev-error-test-backend", msg),
    clearDevErrors: () => ipcRenderer.invoke("dev-error-clear"),
    openDevLogFile: () => ipcRenderer.invoke("dev-error-open-log"),
    getDevLogInfo: () => ipcRenderer.invoke("dev-error-get-info"),
    devLoginWithCookie: (cookie) => ipcRenderer.invoke("auth:dev-login-with-cookie", cookie)
  });
}

Object.freeze(api.ytm);
Object.freeze(api.player);
Object.freeze(api.security);
Object.freeze(api.desktop);
// [FEATURE:DOWNLOADS] INÍCIO
Object.freeze(api.downloads);
// [FEATURE:DOWNLOADS] FIM
contextBridge.exposeInMainWorld("electronAPI", Object.freeze(api));
