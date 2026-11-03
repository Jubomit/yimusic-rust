// Bloqueio local do app (PIN) + preferências de segurança/privacidade.
// - PIN: scrypt + salt aleatório; nunca em texto claro. Arquivo `security.enc` selado com safeStorage (DPAPI).
// - Auto-lock: ociosidade do sistema (powerMonitor), bloqueio de tela e suspensão.
// - Enquanto bloqueado, o main recusa os canais IPC de dados (ver `isLocked()` em main.cjs).
const { app, safeStorage, powerMonitor } = require("electron");
const path = require("path");
const fs = require("fs");
const crypto = require("crypto");

const FILE_NAME = "security.enc";
const AUTO_LOCK_OPTIONS = [0, 1, 5, 15, 30, 60]; // minutos; 0 = desligado
const PIN_MIN = 6;
const PIN_MAX = 32;
const MAX_FREE_ATTEMPTS = 5;
const MAX_BACKOFF_MS = 5 * 60 * 1000;

const defaults = () => ({ autoLockMinutes: 0, pin: null, lyricsExternal: true, failedAttempts: 0, blockedUntil: 0 });

let settings = defaults();
let locked = false;
// Arquivo existe mas não pôde ser lido: não regravar (senão o PIN some de vez)
let prefsUnreadable = false;
let onChange = () => {};
let idleTimer = null;

const filePath = () => path.join(app.getPath("userData"), FILE_NAME);

function encryptionAvailable() {
  try {
    return safeStorage.isEncryptionAvailable();
  } catch {
    return false;
  }
}

function load() {
  settings = defaults();
  prefsUnreadable = false;
  try {
    if (!fs.existsSync(filePath())) return;
    if (!encryptionAvailable()) {
      prefsUnreadable = true;
      return;
    }
    const parsed = JSON.parse(safeStorage.decryptString(fs.readFileSync(filePath())));
    if (AUTO_LOCK_OPTIONS.includes(parsed?.autoLockMinutes)) settings.autoLockMinutes = parsed.autoLockMinutes;
    if (typeof parsed?.lyricsExternal === "boolean") settings.lyricsExternal = parsed.lyricsExternal;
    if (typeof parsed?.pin?.salt === "string" && typeof parsed?.pin?.hash === "string") settings.pin = parsed.pin;
    if (Number.isInteger(parsed?.failedAttempts) && parsed.failedAttempts > 0) settings.failedAttempts = Math.min(parsed.failedAttempts, 1000);
    if (Number.isFinite(parsed?.blockedUntil) && parsed.blockedUntil > 0) settings.blockedUntil = parsed.blockedUntil;
  } catch (err) {
    prefsUnreadable = true;
    console.warn("[Lock] Preferências ilegíveis; arquivo preservado:", err?.message);
  }
}

function save() {
  if (prefsUnreadable) throw new Error("As preferências de segurança não puderam ser lidas. Reinicie o app ou use a purga de pânico.");
  if (!encryptionAvailable()) throw new Error("A proteção de credenciais do Windows (DPAPI) não está disponível.");
  const file = filePath();
  const tmp = `${file}.${crypto.randomBytes(6).toString("hex")}.tmp`;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  try {
    // fsync antes do rename: queda de energia não deixa um security.enc vazio (que abriria "ilegível")
    const fd = fs.openSync(tmp, "w", 0o600);
    try {
      fs.writeSync(fd, safeStorage.encryptString(JSON.stringify(settings)));
      fs.fsyncSync(fd);
    } finally {
      fs.closeSync(fd);
    }
    fs.renameSync(tmp, file);
  } catch (err) {
    try {
      fs.unlinkSync(tmp); // antivírus segurando o arquivo: não deixa o .tmp cifrado para trás
    } catch {
      // já não existe
    }
    throw err;
  }
}

function hashPin(pin, saltHex) {
  return crypto.scryptSync(pin, Buffer.from(saltHex, "hex"), 32, { N: 16384, r: 8, p: 1 }).toString("hex");
}

const validPinFormat = (pin) => typeof pin === "string" && pin.length >= PIN_MIN && pin.length <= PIN_MAX;
// Ao verificar, PINs de 4 a 5 caracteres criados antes do mínimo de 6 continuam valendo
const PIN_MIN_LEGACY = 4;
const verifiablePin = (pin) => typeof pin === "string" && pin.length >= PIN_MIN_LEGACY && pin.length <= PIN_MAX;

function comparePin(pin) {
  if (!settings.pin || !verifiablePin(pin)) return false;
  const expected = Buffer.from(settings.pin.hash, "hex");
  const actual = Buffer.from(hashPin(pin, settings.pin.salt), "hex");
  return expected.length === actual.length && crypto.timingSafeEqual(expected, actual);
}

function persistAttempts() {
  try {
    save();
  } catch {}
}

// Única porta para checar o PIN (unlock, setPin, removePin): backoff persistente contra força bruta
function checkPin(pin) {
  const now = Date.now();
  if (now < settings.blockedUntil) return { ok: false, retryAfterMs: settings.blockedUntil - now };
  if (comparePin(pin)) {
    if (settings.failedAttempts || settings.blockedUntil) {
      settings.failedAttempts = 0;
      settings.blockedUntil = 0;
      persistAttempts();
    }
    return { ok: true };
  }
  settings.failedAttempts += 1;
  let retryAfterMs;
  if (settings.failedAttempts >= MAX_FREE_ATTEMPTS) {
    retryAfterMs = Math.min(1000 * 2 ** Math.min(settings.failedAttempts - MAX_FREE_ATTEMPTS, 20), MAX_BACKOFF_MS);
    settings.blockedUntil = Date.now() + retryAfterMs;
  }
  persistAttempts();
  return { ok: false, error: "PIN incorreto.", retryAfterMs };
}

function setLocked(next) {
  if (locked === next) return;
  locked = next;
  onChange(locked);
}

function getState() {
  return {
    locked,
    hasPin: !!settings.pin,
    autoLockMinutes: settings.autoLockMinutes,
    autoLockOptions: AUTO_LOCK_OPTIONS,
    lyricsExternal: settings.lyricsExternal,
    unreadable: prefsUnreadable,
    pinMin: PIN_MIN,
    pinMax: PIN_MAX
  };
}

function init({ onLockChange }) {
  onChange = onLockChange || (() => {});
  load();
  // Com PIN + auto-lock ativos, o app já abre bloqueado. Preferências ilegíveis = falha fechada:
  // não dá para saber se havia PIN, então abre bloqueado (sai com "Tentar de novo" ou purga de pânico)
  locked = prefsUnreadable || (!!settings.pin && settings.autoLockMinutes > 0);

  const lockIfEnabled = () => {
    if (settings.pin && settings.autoLockMinutes > 0) setLocked(true);
  };
  try {
    powerMonitor.on("lock-screen", lockIfEnabled);
    powerMonitor.on("suspend", lockIfEnabled);
  } catch {}

  idleTimer = setInterval(() => {
    if (locked || !settings.pin || settings.autoLockMinutes <= 0) return;
    try {
      if (powerMonitor.getSystemIdleTime() >= settings.autoLockMinutes * 60) setLocked(true);
    } catch {}
  }, 10_000);
  idleTimer.unref?.();
}

const isLocked = () => locked;
const isUnreadable = () => prefsUnreadable;

function lock() {
  if (!settings.pin) return { success: false, error: "Defina um PIN antes de bloquear." };
  setLocked(true);
  return { success: true };
}

const LOCKED_ERROR = "Desbloqueie o app antes de alterar as preferências de segurança.";

const UNREADABLE_ERROR =
  "As preferências de segurança não puderam ser lidas. Tente de novo, reinicie o app ou use a purga de pânico (apaga a sessão salva).";

// Preferências ilegíveis: tenta ler de novo (o DPAPI pode ter voltado). Legíveis e sem PIN = libera
function retryLoad() {
  if (!prefsUnreadable) return { success: true, state: getState() };
  load();
  if (prefsUnreadable) return { success: false, error: UNREADABLE_ERROR };
  if (!settings.pin) setLocked(false);
  return { success: true, state: getState() };
}

function unlock(pin) {
  if (prefsUnreadable) return { success: false, error: UNREADABLE_ERROR };
  const res = checkPin(pin);
  if (res.ok) {
    setLocked(false);
    return { success: true };
  }
  return { success: false, error: res.error, retryAfterMs: res.retryAfterMs };
}

// Aplica a mudança, grava e desfaz em memória se a gravação falhar
function commit(mutate) {
  const snapshot = { ...settings };
  mutate();
  try {
    save();
  } catch (err) {
    settings = snapshot;
    return { success: false, error: err.message };
  }
  return { success: true, state: getState() };
}

function setPin({ pin, currentPin }) {
  if (locked) return { success: false, error: LOCKED_ERROR };
  if (!validPinFormat(pin)) return { success: false, error: `O PIN deve ter de ${PIN_MIN} a ${PIN_MAX} caracteres.` };
  if (settings.pin) {
    const res = checkPin(currentPin);
    if (!res.ok) return { success: false, error: res.error || "PIN atual incorreto.", retryAfterMs: res.retryAfterMs };
  }
  const salt = crypto.randomBytes(16).toString("hex");
  return commit(() => {
    settings.pin = { salt, hash: hashPin(pin, salt) };
  });
}

function removePin({ currentPin }) {
  // security.enc ilegível: sem PIN carregado não há o que remover (antes respondia sucesso com qualquer PIN)
  if (prefsUnreadable) return { success: false, error: UNREADABLE_ERROR };
  if (!settings.pin) return { success: true, state: getState() };
  const res = checkPin(currentPin);
  if (!res.ok) return { success: false, error: res.error || "PIN atual incorreto.", retryAfterMs: res.retryAfterMs };
  const out = commit(() => {
    settings.pin = null;
    settings.autoLockMinutes = 0;
  });
  if (out.success) setLocked(false);
  return out;
}

function setAutoLock(minutes, currentPin) {
  if (locked) return { success: false, error: LOCKED_ERROR };
  if (!AUTO_LOCK_OPTIONS.includes(minutes)) return { success: false, error: "Valor inválido." };
  if (minutes > 0 && !settings.pin) return { success: false, error: "Defina um PIN antes de ativar o bloqueio automático." };
  // Desligar ou aumentar o tempo do bloqueio automático exige o PIN (senão quem pega o app aberto
  // afrouxa a proteção); ligar ou diminuir é livre
  if (settings.pin && settings.autoLockMinutes > 0 && (minutes === 0 || minutes > settings.autoLockMinutes)) {
    const res = checkPin(currentPin);
    if (!res.ok) {
      return { success: false, needsPin: true, error: res.error || "Digite o PIN para desligar.", retryAfterMs: res.retryAfterMs };
    }
  }
  return commit(() => {
    settings.autoLockMinutes = minutes;
  });
}

function setLyricsExternal(enabled) {
  if (locked) return { success: false, error: LOCKED_ERROR };
  return commit(() => {
    settings.lyricsExternal = enabled === true;
  });
}

const lyricsExternalEnabled = () => settings.lyricsExternal;

// Pânico: esquece PIN e preferências (sobrescreve o arquivo antes de remover)
function wipe() {
  settings = defaults();
  prefsUnreadable = false;
  locked = false;
  const dir = path.dirname(filePath());
  let ok = true;
  // Arquivo principal e resíduos `security.enc.*.tmp`: sobrescreve in-place (r+) antes de remover
  let names = [];
  try {
    names = fs.readdirSync(dir).filter((n) => n === FILE_NAME || (n.startsWith(`${FILE_NAME}.`) && n.endsWith(".tmp")));
  } catch {}
  for (const name of names) {
    const file = path.join(dir, name);
    try {
      const size = fs.statSync(file).size;
      const fd = fs.openSync(file, "r+");
      try {
        fs.writeSync(fd, crypto.randomBytes(size), 0, size, 0);
        fs.fsyncSync(fd);
        fs.writeSync(fd, Buffer.alloc(size, 0), 0, size, 0);
        fs.fsyncSync(fd);
      } finally {
        fs.closeSync(fd);
      }
      fs.unlinkSync(file);
    } catch {
      ok = false;
    }
  }
  onChange(false);
  return ok;
}

module.exports = {
  init,
  getState,
  isLocked,
  isUnreadable,
  retryLoad,
  lock,
  unlock,
  setPin,
  removePin,
  setAutoLock,
  setLyricsExternal,
  lyricsExternalEnabled,
  wipe
};
