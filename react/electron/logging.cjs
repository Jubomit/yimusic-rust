// Dev Error Log do processo principal: arquivo com redação de segredos e rotação, terminal colorido
// e (só em dev) envio ao renderer. Ver docs/DEV_ERROR_LOG.md.
const { app, ipcMain, shell } = require("electron");
const path = require("path");
const fs = require("fs");
const { shredFile } = require("./vault.cjs");
const { redactSecrets, redactDeep } = require("./security-utils.cjs");
const { IS_DEV } = require("./app-env.cjs");

// Diretório e arquivo persistente de Dev Error Logs
// Empacotado (asar) é somente leitura: usa userData. Teste E2E também (a purga do teste não apaga o log do repo)
const LOGS_DIR = app.isPackaged || process.env.YIMUSIC_TEST_USER_DATA
  ? path.join(app.getPath("userData"), "logs")
  : path.join(__dirname, "../logs");
const DEV_LOG_FILE = path.join(LOGS_DIR, "dev-errors.log");

// Fila de appends: serializa as escritas assíncronas mantendo a ordem dos registros
let logAppendQueue = Promise.resolve();

let getWindow = () => null;
function setWindowProvider(fn) {
  getWindow = fn;
}

function ensureLogsDir() {
  try {
    if (!fs.existsSync(LOGS_DIR)) {
      fs.mkdirSync(LOGS_DIR, { recursive: true, mode: 0o700 });
    }
  } catch (e) {
    console.error("Falha ao criar diretório de logs:", e);
  }
}

const LOG_MAX_BYTES = 1024 * 1024;
// Tamanho em cache: -1 = desconhecido (descoberto via statSync na 1ª rotação/checagem)
let logSizeCache = -1;
function rotateLogIfNeeded() {
  try {
    if (!fs.existsSync(DEV_LOG_FILE) || fs.statSync(DEV_LOG_FILE).size < LOG_MAX_BYTES) return;
    const old = `${DEV_LOG_FILE}.1`;
    if (fs.existsSync(old)) shredFile(old);
    fs.renameSync(DEV_LOG_FILE, old);
    logSizeCache = 0;
  } catch {}
}

// Append assíncrono em fila: preserva a ordem dos registros sem travar o main process.
// Falha marca o cache como desconhecido para o próximo append re-sincronizar com o disco.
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

  logAppendQueue = logAppendQueue
    .then(() => fs.promises.appendFile(DEV_LOG_FILE, logEntry, "utf-8"))
    .then(() => {
      logSizeCache += Buffer.byteLength(logEntry, "utf-8");
    })
    .catch((err) => {
      logSizeCache = -1; // re-sincroniza com o disco no próximo append
      console.error("Erro ao salvar log no arquivo:", err);
    });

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
  const mainWindow = getWindow();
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
    } catch {}
  }
}

// Intercepta erros globais no Node/Electron (Backend)
function installProcessHandlers() {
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
}

// Sobrescreve e remove os arquivos de log (dev-errors.log e a rotação .1)
function wipeLogs() {
  // Um try por arquivo: se o primeiro falhar (antivírus segurando) o rotacionado ainda é destruído
  let ok = true;
  for (const file of [DEV_LOG_FILE, `${DEV_LOG_FILE}.1`]) {
    try {
      shredFile(file);
    } catch {
      ok = false;
    }
  }
  return ok;
}

// IPC do Dev Error Log: só existe em modo dev (ausente em produção)
function registerDevLogIpc({ secureHandle, isTrustedSender }) {
  if (!IS_DEV) return;

  ipcMain.on("dev-error-from-frontend", (event, errorData) => {
    if (!isTrustedSender(event)) return;
    writeDevErrorLog({
      source: "FRONTEND",
      type: errorData?.type || "FrontendError",
      message: errorData?.message || "Erro não especificado no front-end",
      stack: errorData?.stack || "",
      extra: errorData?.extra || null
    });
  });

  secureHandle("dev-error-test-backend", async (_event, customMsg) => {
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

  secureHandle("dev-error-clear", async () => {
    try {
      if (fs.existsSync(DEV_LOG_FILE)) {
        fs.writeFileSync(DEV_LOG_FILE, "", "utf-8");
      }
      return { success: true };
    } catch (e) {
      return { success: false, error: e.message };
    }
  });

  secureHandle("dev-error-open-log", async () => {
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

  secureHandle("dev-error-get-info", async () => {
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
}

module.exports = { setWindowProvider, writeDevErrorLog, installProcessHandlers, wipeLogs, registerDevLogIpc };
