/**
 * YiMusic — Cofre Criptográfico de Sessão (vault.enc)
 *
 * Toda credencial de sessão do Google/YouTube Music é selada com a API
 * `safeStorage` do Electron, que no Windows delega para o DPAPI
 * (chave vinculada ao usuário do Windows + máquina).
 *
 * Regras de segurança:
 *  - Nada é gravado em texto claro (Zero-Plaintext).
 *  - O arquivo legado `ytm-session.json` é migrado e destruído automaticamente.
 *  - A purga sobrescreve o arquivo antes de removê-lo.
 *  - Este módulo NUNCA deve ser exposto ao processo de renderização.
 */
const { safeStorage, app } = require("electron");
const path = require("path");
const fs = require("fs");
const crypto = require("crypto");

// Nomes de cookies que comprovam uma sessão autenticada do Google/YouTube
const AUTH_COOKIE_MARKERS = ["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID", "SID", "LOGIN_INFO"];

// Última sessão decifrada, válida enquanto mtime+tamanho de vault.enc não mudarem (só em memória do main)
let cached = null;
// Última leitura do cofre falhou (arquivo existe mas não decifrou): diferente de "sem sessão"
let lastLoadFailed = false;

// Caminhos resolvidos sob demanda (app.getPath só é chamado quando necessário)
function getVaultFile() {
  return path.join(app.getPath("userData"), "vault.enc");
}

function getLegacyFile() {
  return path.join(app.getPath("userData"), "ytm-session.json");
}

/**
 * Verifica se a sessão contém dados autênticos (tokens OAuth ou cookies com marcadores reais)
 */
function looksLikeAuthenticatedSession(sessionData) {
  if (!sessionData) return false;
  if (typeof sessionData === "object" && sessionData.type === "oauth" && sessionData.tokens?.access_token) {
    return true;
  }
  if (typeof sessionData === "string") {
    return AUTH_COOKIE_MARKERS.some((name) => sessionData.includes(`${name}=`));
  }
  return false;
}

/**
 * Indica se o DPAPI (safeStorage) está disponível nesta máquina/usuário.
 * Observação: no Windows só retorna um valor confiável após `app.whenReady()`.
 */
function isEncryptionAvailable() {
  try {
    return safeStorage.isEncryptionAvailable();
  } catch {
    return false;
  }
}

/**
 * Sobrescreve um arquivo com zeros e o remove fisicamente
 */
function shredFile(filePath) {
  if (!fs.existsSync(filePath)) return;
  try {
    const size = fs.statSync(filePath).size;
    if (size > 0) {
      const fd = fs.openSync(filePath, "r+");
      try {
        // Duas passagens: dados aleatórios e depois zeros
        fs.writeSync(fd, crypto.randomBytes(size), 0, size, 0);
        fs.fsyncSync(fd);
        fs.writeSync(fd, Buffer.alloc(size, 0), 0, size, 0);
        fs.fsyncSync(fd);
      } finally {
        fs.closeSync(fd);
      }
    }
  } catch {
    // Mesmo que a sobrescrita falhe, ainda tentamos excluir o arquivo
  }
  fs.unlinkSync(filePath);
}

// Resíduos de escrita atômica interrompida (vault.enc.<hex>.tmp) também carregam a sessão cifrada
function orphanTempFiles() {
  try {
    const dir = path.dirname(getVaultFile());
    return fs
      .readdirSync(dir)
      .filter((name) => /^vault\.enc\.[0-9a-f]+\.tmp$/.test(name))
      .map((name) => path.join(dir, name));
  } catch {
    return [];
  }
}

/**
 * Salva a sessão (string de cookies ou objeto de credenciais OAuth) com criptografia DPAPI (Windows)
 */
function saveSecureSession(sessionPayload) {
  if (!sessionPayload) {
    throw new Error("Conteúdo de sessão inválido para criptografia.");
  }

  const serialized = typeof sessionPayload === "string" ? sessionPayload : JSON.stringify(sessionPayload);
  if (!serialized || typeof serialized !== "string") {
    throw new Error("Falha ao serializar sessão para o cofre.");
  }

  // Verifica se o Windows oferece suporte a criptografia no hardware/usuário atual
  if (!isEncryptionAvailable()) {
    throw new Error("A API de proteção de credenciais do Windows (DPAPI) não está disponível.");
  }

  cached = null;
  const vaultFile = getVaultFile();
  const encryptedBuffer = safeStorage.encryptString(serialized);
  // Escrita atômica: grava em arquivo temporário e renomeia (evita cofre corrompido em queda de energia)
  const tmpFile = `${vaultFile}.${crypto.randomBytes(6).toString("hex")}.tmp`;
  fs.mkdirSync(path.dirname(vaultFile), { recursive: true });
  try {
    // fsync antes do rename: queda de energia não deixa um vault.enc vazio (perderia a sessão)
    const fd = fs.openSync(tmpFile, "w", 0o600);
    try {
      fs.writeSync(fd, encryptedBuffer);
      fs.fsyncSync(fd);
    } finally {
      fs.closeSync(fd);
    }
    fs.renameSync(tmpFile, vaultFile);
  } catch (err) {
    try {
      fs.unlinkSync(tmpFile); // antivírus segurando o arquivo: não deixa o .tmp cifrado para trás
    } catch {}
    throw err;
  }

  // Cofre existe de novo: invalida o cache negativo de existência
  vaultExistsCache = { value: true, at: Date.now() };

  // Se existir o arquivo antigo em texto plano, destrói imediatamente para evitar vazamento
  try {
    shredFile(getLegacyFile());
  } catch {}
}

/**
 * Migração transparente do arquivo legado em texto plano (ytm-session.json → vault.enc)
 * Retorna o cookie migrado ou null.
 */
// #Fase4: a checagem de migração legada roda 1× por boot — depois disso o resultado é
// memoizado (o arquivo legado, quando existiu, já foi destruído ou migrado na 1ª chamada)
let legacyMigrationDone = false;
function migrateLegacySession() {
  if (legacyMigrationDone) return null;
  const legacyFile = getLegacyFile();
  if (!fs.existsSync(legacyFile)) {
    legacyMigrationDone = true;
    return null;
  }

  // Se o cofre já existe, o legado é apenas lixo perigoso: destruir
  if (fs.existsSync(getVaultFile())) {
    try { shredFile(legacyFile); } catch {}
    legacyMigrationDone = true;
    return null;
  }

  try {
    const raw = JSON.parse(fs.readFileSync(legacyFile, "utf-8"));
    if (looksLikeAuthenticatedSession(raw?.cookie)) {
      saveSecureSession(raw.cookie); // também destrói o legado
      console.info("[Vault] Sessão legada migrada para vault.enc (DPAPI).");
      legacyMigrationDone = true;
      return raw.cookie;
    }
    // Conteúdo inválido: remove
    shredFile(legacyFile);
  } catch (err) {
    console.warn("[Vault] Falha na migração do arquivo legado:", err?.message);
  }
  legacyMigrationDone = true;
  return null;
}

// #Fase4: cache negativo de existsSync com TTL curto — chamadas IPC frequentes (ytm:*)
// não repetem a syscall quando o cofre não existe. Só de existência: o conteúdo é
// sempre revalidado por statSync (mtime+size) abaixo, então sessão nova nunca é perdida.
const VAULT_EXISTS_TTL_MS = 5000;
let vaultExistsCache = { value: false, at: 0 };
function vaultFileExists() {
  if (Date.now() - vaultExistsCache.at < VAULT_EXISTS_TTL_MS) return vaultExistsCache.value;
  const exists = fs.existsSync(getVaultFile());
  vaultExistsCache = { value: exists, at: Date.now() };
  return exists;
}

/**
 * Lê e descriptografa a sessão salva (retorna string de cookie ou objeto OAuth)
 */
function loadSecureSession() {
  const migrated = migrateLegacySession();
  if (migrated) return migrated;

  const vaultFile = getVaultFile();
  lastLoadFailed = false;
  if (!vaultFileExists()) return null;

  if (!isEncryptionAvailable()) {
    console.warn("[Vault] DPAPI indisponível no momento; a sessão não pode ser aberta.");
    return null;
  }

  try {
    // Cache em memória (DPAPI + leitura síncrona rodam a cada chamada ytm:*): vale enquanto o arquivo não mudar
    const stat = fs.statSync(vaultFile);
    const stamp = `${stat.mtimeMs}:${stat.size}`;
    if (cached && cached.stamp === stamp) return cached.session;

    const encryptedData = fs.readFileSync(vaultFile);
    const decrypted = safeStorage.decryptString(encryptedData);

    // Tenta interpretar como objeto JSON estruturado (ex.: credenciais OAuth da Google)
    try {
      const parsed = JSON.parse(decrypted);
      if (parsed && typeof parsed === "object" && looksLikeAuthenticatedSession(parsed)) {
        cached = { stamp, session: parsed };
        return parsed;
      }
    } catch {}

    // Interpreta como string tradicional de cookies
    if (looksLikeAuthenticatedSession(decrypted)) {
      cached = { stamp, session: decrypted };
      return decrypted;
    }

    // Sessão sem tokens reais: limpa para evitar estado fantasma
    clearSecureSession();
    return null;
  } catch (err) {
    // NÃO apaga o cofre: o erro pode ser transitório (DPAPI/disco). Um novo login sobrescreve o arquivo.
    cached = null;
    lastLoadFailed = true;
    console.error("[Vault] Falha ao abrir a sessão (erro transitório, chave alterada ou arquivo corrompido):", err?.message);
    return null;
  }
}

/**
 * Indica se existe um cofre gravado em disco (sem descriptografá-lo)
 */
function hasSecureSession() {
  try {
    return vaultFileExists();
  } catch {
    return false;
  }
}

/**
 * Purga completa de credenciais locais (Destruição Segura)
 */
function clearSecureSession() {
  cached = null;
  let ok = true;
  for (const file of [getVaultFile(), getLegacyFile(), ...orphanTempFiles()]) {
    try {
      shredFile(file);
    } catch (e) {
      ok = false;
      console.error("[Vault] Erro na purga de credenciais:", e?.message);
    }
  }
  // Cofre não existe mais: invalida o cache de existência
  vaultExistsCache = { value: false, at: Date.now() };
  return ok;
}

module.exports = {
  saveSecureSession,
  loadSecureSession,
  clearSecureSession,
  hasSecureSession,
  isEncryptionAvailable,
  looksLikeAuthenticatedSession,
  vaultLoadFailed: () => lastLoadFailed,
  shredFile
};
