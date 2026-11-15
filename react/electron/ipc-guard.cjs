// Isolamento IPC: somente a janela principal do app pode chamar canais sensíveis.
// secureHandle = remetente confiável + app desbloqueado (salvo exceções) + limite de taxa por canal.
const { ipcMain } = require("electron");
const lock = require("./lock.cjs");
const { createRateLimiter } = require("./security-utils.cjs");
const { isAppFileUrl, isDevOrigin } = require("./app-env.cjs");
const { writeDevErrorLog } = require("./logging.cjs");

// Canais que continuam respondendo com o app bloqueado (PIN)
const LOCK_EXEMPT = new Set(["auth:get-account", "auth:security-status", "app:get-version", "auth:cancel-browser-login"]);
// Purga de pânico responde bloqueado só com security.enc ilegível: única saída sem PIN (apaga, não expõe dados)
const isLockExempt = (channel) =>
  channel.startsWith("security:") || LOCK_EXEMPT.has(channel) || (channel === "auth:panic-purge" && lock.isUnreadable());

// Limites de taxa por canal [máximo, janela em ms]
const RATE_LIMITS = {
  "ytm:search": [15, 10_000],
  // Cada chamada vira vários pedidos ao YouTube (Início segue até 8 continuações; biblioteca e curtidas paginam)
  "ytm:home": [10, 10_000],
  "ytm:library": [10, 10_000],
  "ytm:liked": [10, 10_000],
  "ytm:like": [10, 10_000],
  "ytm:playlist-add": [10, 10_000],
  "ytm:playlist-create": [5, 60_000],
  "ytm:playlist-remove": [10, 10_000],
  "ytm:playlist-replace": [5, 10_000],
  "ytm:playlist-dedupe": [3, 60_000],
  "ytm:playlist-update": [10, 60_000],
  "ytm:playlist-delete": [5, 60_000],
  "ytm:lyrics": [20, 10_000],
  "ytm:cover-color": [20, 10_000],
  "player:load": [20, 10_000],
  // Comandos novos do player (velocidade e compressor): registrados com playerSend em ipc-handlers.cjs,
  // que consulta esta tabela via rateLimitFor (o padrão 200/s fica para os canais antigos)
  "player:set-rate": [20, 10_000],
  "player:set-compressor": [20, 10_000],
  "auth:google-login": [6, 60_000],
  "auth:google-sandbox-login": [6, 60_000],
  "auth:browser-login": [6, 60_000],
  "auth:cancel-browser-login": [10, 10_000],
  "auth:start-device-login": [6, 60_000],
  "auth:sync-library": [6, 60_000],
  "auth:import-cookie": [6, 60_000],
  "open-external": [10, 10_000],
  "auth:get-account": [10, 10_000],
  "auth:logout": [6, 60_000],
  "auth:panic-purge": [6, 60_000],
  "security:unlock": [10, 10_000],
  "security:retry-load": [6, 60_000],
  "security:set-pin": [6, 60_000],
  "security:remove-pin": [6, 60_000],
  "security:set-autolock": [10, 10_000],
  "security:set-lyrics-external": [10, 10_000],
  // [FEATURE:DOWNLOADS] INÍCIO — limites de taxa dos canais de downloads offline
  "downloads:list": [30, 10_000],
  "downloads:add": [20, 10_000],
  "downloads:remove": [30, 10_000],
  "downloads:cancel": [30, 10_000],
  "downloads:clear": [6, 60_000],
  "downloads:lyrics": [30, 10_000],
  // #16 (Fase 4): exportar letra (.lrc/.txt) — diálogo de salvar e gravação no disco
  "downloads:export-lyrics": [10, 60_000],
  // #53 (Fase 11): cota de espaço dos downloads em GB (0 = ilimitado) — o valor vale para a sessão
  "downloads:set-quota": [10, 60_000],
  // #67 (Fase 11): item de inicialização do Windows — escrita no registro é rara e local
  "settings:get-login-item": [20, 10_000],
  "settings:set-login-item": [10, 60_000],
  // #78 (Fase 11): notificação nativa de troca de faixa — uma por faixa nova, com skips rápidos cobertos
  "desktop:notify-track": [6, 10_000]
  // [FEATURE:DOWNLOADS] FIM
};
const DEFAULT_YTM_LIMIT = [40, 10_000];

// #Fase4: remetente rejeitado dispara existsSync+statSync+appendFileSync+regex síncronos
// a cada chamada — um renderer hostil bombardeando canais IPC travaria o main process.
// O throw de segurança continua em TODA chamada; só o log é limitado (10 em 10 s).
const senderRejectLogLimiter = createRateLimiter({ max: 10, windowMs: 10_000 });

function limiterFor(channel) {
  const cfg = RATE_LIMITS[channel] || (channel.startsWith("ytm:") ? DEFAULT_YTM_LIMIT : null);
  return cfg ? createRateLimiter({ max: cfg[0], windowMs: cfg[1] }) : null;
}

// Limite cadastrado para um canal (ou null): o playerSend de ipc-handlers.cjs usa para os canais
// novos de comando do player sem duplicar os números da tabela
const rateLimitFor = (channel) => RATE_LIMITS[channel] || null;

function createIpcGuard({ getMainWindow }) {
  function isTrustedSender(event) {
    const mainWindow = getMainWindow();
    if (!mainWindow || mainWindow.isDestroyed()) return false;
    if (event.sender !== mainWindow.webContents) return false;

    const frameUrl = event.senderFrame?.url || "";
    if (isAppFileUrl(frameUrl)) return true;
    return isDevOrigin(frameUrl);
  }

  function secureHandle(channel, handler) {
    const limiter = limiterFor(channel);
    ipcMain.handle(channel, async (event, ...args) => {
      if (!isTrustedSender(event)) {
        if (senderRejectLogLimiter()) {
          writeDevErrorLog({
            source: "BACKEND",
            type: "IpcSenderRejected",
            message: `Chamada IPC "${channel}" recusada: remetente não autorizado.`,
            extra: { url: event.senderFrame?.url || null }
          });
        }
        throw new Error("Remetente IPC não autorizado.");
      }
      if (lock.isLocked() && !isLockExempt(channel)) throw new Error("O app está bloqueado.");
      if (limiter && !limiter()) throw new Error("Muitas requisições. Aguarde um instante.");
      return handler(event, ...args);
    });
  }

  return { isTrustedSender, secureHandle };
}

module.exports = { createIpcGuard, rateLimitFor };
