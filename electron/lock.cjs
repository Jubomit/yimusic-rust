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
const PIN_MIN = 4;
const PIN_MAX = 32;
const MAX_FREE_ATTEMPTS = 5;
const MAX_BACKOFF_MS = 5 * 60 * 1000;

const defaults = () => ({ autoLockMinutes: 0, pin: null, lyricsExternal: true });

let settings = defaults();
let locked = false;
let failedAttempts = 0;
let blockedUntil = 0;
let onChange = () => {};
let idleTimer = null;

const filePath = () => path.join(app.getPath("userData"), FILE_NAME);

function encryptionAvailable() {
  try {
    return safeStorage.isEncryptionAvailable();
  } catch (_) {
    return false;
  }
}

function load() {
  settings = defaults();
  try {
    if (!fs.existsSync(filePath()) || !encryptionAvailable()) return;
    const parsed = JSON.parse(safeStorage.decryptString(fs.readFileSync(filePath())));
    if (AUTO_LOCK_OPTIONS.includes(parsed?.autoLockMinutes)) settings.autoLockMinutes = parsed.autoLockMinutes;
    if (typeof parsed?.lyricsExternal === "boolean") settings.lyricsExternal = parsed.lyricsExternal;
    if (typeof parsed?.pin?.salt === "string" && typeof parsed?.pin?.hash === "string") settings.pin = parsed.pin;
  } catch (err) {
    console.warn("[Lock] Preferências ilegíveis; usando padrões:", err?.message);
  }
}

function save() {
  if (!encryptionAvailable()) throw new Error("A proteção de credenciais do Windows (DPAPI) não está disponível.");
  const file = filePath();
  const tmp = `${file}.${crypto.randomBytes(6).toString("hex")}.tmp`;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(tmp, safeStorage.encryptString(JSON.stringify(settings)), { mode: 0o600 });
  fs.renameSync(tmp, file);
}

function hashPin(pin, saltHex) {
  return crypto.scryptSync(pin, Buffer.from(saltHex, "hex"), 32, { N: 16384, r: 8, p: 1 }).toString("hex");
}

function verifyPin(pin) {
  if (!settings.pin || typeof pin !== "string") return false;
  const expected = Buffer.from(settings.pin.hash, "hex");
  const actual = Buffer.from(hashPin(pin, settings.pin.salt), "hex");
  return expected.length === actual.length && crypto.timingSafeEqual(expected, actual);
}

const validPinFormat = (pin) => typeof pin === "string" && pin.length >= PIN_MIN && pin.length <= PIN_MAX;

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
    pinMin: PIN_MIN,
    pinMax: PIN_MAX
  };
}

function init({ onLockChange }) {
  onChange = onLockChange || (() => {});
  load();
  // Com PIN + auto-lock ativos, o app já abre bloqueado
  locked = !!settings.pin && settings.autoLockMinutes > 0;

  const lockIfEnabled = () => {
    if (settings.pin && settings.autoLockMinutes > 0) setLocked(true);
  };
  try {
    powerMonitor.on("lock-screen", lockIfEnabled);
    powerMonitor.on("suspend", lockIfEnabled);
  } catch (_) {}

  idleTimer = setInterval(() => {
    if (locked || !settings.pin || settings.autoLockMinutes <= 0) return;
    try {
      if (powerMonitor.getSystemIdleTime() >= settings.autoLockMinutes * 60) setLocked(true);
    } catch (_) {}
  }, 10_000);
  idleTimer.unref?.();
}

const isLocked = () => locked;

function lock() {
  if (!settings.pin) return { success: false, error: "Defina um PIN antes de bloquear." };
  setLocked(true);
  return { success: true };
}

function unlock(pin) {
  const now = Date.now();
  if (now < blockedUntil) return { success: false, retryAfterMs: blockedUntil - now };
  if (verifyPin(pin)) {
    failedAttempts = 0;
    blockedUntil = 0;
    setLocked(false);
    return { success: true };
  }
  failedAttempts += 1;
  if (failedAttempts >= MAX_FREE_ATTEMPTS) {
    const wait = Math.min(1000 * 2 ** (failedAttempts - MAX_FREE_ATTEMPTS), MAX_BACKOFF_MS);
    blockedUntil = Date.now() + wait;
    return { success: false, error: "PIN incorreto.", retryAfterMs: wait };
  }
  return { success: false, error: "PIN incorreto." };
}

function setPin({ pin, currentPin }) {
  if (!validPinFormat(pin)) return { success: false, error: `O PIN deve ter de ${PIN_MIN} a ${PIN_MAX} caracteres.` };
  if (settings.pin && !verifyPin(currentPin)) return { success: false, error: "PIN atual incorreto." };
  const salt = crypto.randomBytes(16).toString("hex");
  settings.pin = { salt, hash: hashPin(pin, salt) };
  try {
    save();
  } catch (err) {
    settings.pin = null;
    return { success: false, error: err.message };
  }
  return { success: true, state: getState() };
}

function removePin({ currentPin }) {
  if (!settings.pin) return { success: true, state: getState() };
  if (!verifyPin(currentPin)) return { success: false, error: "PIN atual incorreto." };
  settings.pin = null;
  settings.autoLockMinutes = 0;
  save();
  return { success: true, state: getState() };
}

function setAutoLock(minutes) {
  if (!AUTO_LOCK_OPTIONS.includes(minutes)) return { success: false, error: "Valor inválido." };
  if (minutes > 0 && !settings.pin) return { success: false, error: "Defina um PIN antes de ativar o bloqueio automático." };
  settings.autoLockMinutes = minutes;
  save();
  return { success: true, state: getState() };
}

function setLyricsExternal(enabled) {
  settings.lyricsExternal = enabled === true;
  save();
  return { success: true, state: getState() };
}

const lyricsExternalEnabled = () => settings.lyricsExternal;

// Pânico: esquece PIN e preferências (sobrescreve o arquivo antes de remover)
function wipe() {
  settings = defaults();
  locked = false;
  failedAttempts = 0;
  blockedUntil = 0;
  const file = filePath();
  try {
    if (fs.existsSync(file)) {
      const size = fs.statSync(file).size;
      fs.writeFileSync(file, crypto.randomBytes(size));
      fs.writeFileSync(file, Buffer.alloc(size, 0));
      fs.unlinkSync(file);
    }
    onChange(false);
    return true;
  } catch (_) {
    return false;
  }
}

module.exports = {
  init,
  getState,
  isLocked,
  lock,
  unlock,
  setPin,
  removePin,
  setAutoLock,
  setLyricsExternal,
  lyricsExternalEnabled,
  wipe
};
