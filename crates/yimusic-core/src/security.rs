use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::util::write_atomic;
use crate::vault::{dpapi, read_electron_encrypted, shred_file};

const EXTERNAL_HOSTS: [&str; 9] = [
    "google.com",
    "www.google.com",
    "accounts.google.com",
    "myaccount.google.com",
    "support.google.com",
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
];

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn starts_with_segment(path: &str, names: &[&str]) -> bool {
    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
    names.iter().any(|n| first.eq_ignore_ascii_case(n))
}

/// SEC-17: path já decodificado (`%2F`, `%5C` e `%2E` viram `/`, `\` e `.`)
/// normalizado antes da checagem de redirecionadores: `\` vira `/`, barras
/// repetidas e segmentos `.` somem e `..` volta um nível.
fn normalize_path(decoded: &str) -> String {
    let unified = decoded.replace('\\', "/");
    let mut segments: Vec<&str> = Vec::new();
    for seg in unified.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            s => segments.push(s),
        }
    }
    format!("/{}", segments.join("/"))
}

pub fn is_external_open_allowed(raw: &str) -> bool {
    if raw.len() > 2048 {
        return false;
    }
    let Ok(u) = reqwest::Url::parse(raw) else {
        return false;
    };
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    if !EXTERNAL_HOSTS.contains(&host.as_str()) {
        return false;
    }
    let Some(decoded) = percent_decode(u.path()) else {
        return false;
    };
    let path = normalize_path(&decoded);
    if host.ends_with("google.com")
        && starts_with_segment(&path, &["url", "amp", "translate", "search"])
    {
        return false;
    }
    !starts_with_segment(&path, &["redirect", "attribution_link"])
}

#[cfg(windows)]
pub fn open_external(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !is_external_open_allowed(url) {
        return false;
    }
    let Ok(href) = reqwest::Url::parse(url) else {
        return false;
    };
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let (verb, file) = (wide("open"), wide(href.as_str()));
    // SAFETY: strings UTF-16 terminadas em zero que vivem até o fim da chamada; demais ponteiros nulos
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    rc as isize > 32
}

#[cfg(not(windows))]
pub fn open_external(url: &str) -> bool {
    is_external_open_allowed(url)
}

pub const SECURITY_FILE: &str = "security.rs.enc";
pub const ELECTRON_SECURITY_FILE: &str = "security.enc";
const MAGIC: &[u8; 4] = b"YMS1";
pub const AUTO_LOCK_OPTIONS: [u32; 6] = [0, 1, 5, 15, 30, 60];
/// PIN novo: mínimo de 8 caracteres. PINs antigos de 4–7 continuam aceitos
/// para não trancar usuários existentes; o hash é atualizado no próximo unlock.
pub const PIN_MIN: usize = 8;
pub const PIN_MAX: usize = 32;
const PIN_MIN_LEGACY: usize = 4;
const MAX_FREE_ATTEMPTS: u32 = 5;
const MAX_BACKOFF_MS: f64 = 5.0 * 60.0 * 1000.0;

// Argon2id: 64 MiB, 3 passadas, 1 thread. Saída de 64 bytes: os 32 primeiros
// bytes verificam o PIN; os 32 últimos são a KEK que embrulha a chave do cofre.
const KDF_M_COST: u32 = 64 * 1024;
const KDF_T_COST: u32 = 3;
const KDF_P_COST: u32 = 1;
const KDF_OUTPUT: usize = 64;
const VAULT_KEY_AAD: &[u8] = b"YiMusic vault key v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinKdf {
    /// Hash legado do app Electron (scrypt N=2^14, r=8, p=1).
    #[default]
    Scrypt,
    Argon2id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WrappedVaultKey {
    pub nonce: String,
    pub wrapped: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinHash {
    pub salt: String,
    pub hash: String,
    #[serde(default)]
    pub kdf: PinKdf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<WrappedVaultKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LockSettings {
    pub auto_lock_minutes: u32,
    pub pin: Option<PinHash>,
    pub lyrics_external: bool,
    pub failed_attempts: u32,
    pub blocked_until: f64,
}

impl Default for LockSettings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: 0,
            pin: None,
            lyrics_external: true,
            failed_attempts: 0,
            blocked_until: 0.0,
        }
    }
}

impl LockSettings {
    fn sanitize(mut self) -> Self {
        if !AUTO_LOCK_OPTIONS.contains(&self.auto_lock_minutes) {
            self.auto_lock_minutes = 0;
        }
        self.failed_attempts = self.failed_attempts.min(1000);
        if !self.blocked_until.is_finite() || self.blocked_until < 0.0 {
            self.blocked_until = 0.0;
        }
        let hex = |s: &str| {
            !s.is_empty() && s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if self
            .pin
            .as_ref()
            .is_some_and(|p| !hex(&p.salt) || !hex(&p.hash))
        {
            self.pin = None;
        }
        self
    }
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn hash_pin(pin: &str, salt: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let params = scrypt::Params::new(14, 8, 1, 32).ok()?;
    let mut out = Zeroizing::new(vec![0u8; 32]);
    scrypt::scrypt(pin.as_bytes(), salt, &params, &mut out).ok()?;
    Some(out)
}

fn argon2_params() -> Option<Params> {
    Params::new(KDF_M_COST, KDF_T_COST, KDF_P_COST, Some(KDF_OUTPUT)).ok()
}

/// Deriva 64 bytes do PIN. Primeira metade: verificador. Segunda: KEK.
fn derive_pin(pin: &str, salt: &[u8]) -> Option<Zeroizing<[u8; KDF_OUTPUT]>> {
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params()?);
    let mut out = Zeroizing::new([0u8; KDF_OUTPUT]);
    argon
        .hash_password_into(pin.as_bytes(), salt, out.as_mut())
        .ok()?;
    Some(out)
}

fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0u8; N];
    getrandom::getrandom(&mut out).ok()?;
    Some(out)
}

fn random_vault_key() -> Option<Zeroizing<[u8; 32]>> {
    random_bytes::<32>().map(Zeroizing::new)
}

fn wrap_vault_key(kek: &[u8], key: &[u8; 32]) -> Option<WrappedVaultKey> {
    let cipher = Aes256Gcm::new_from_slice(kek).ok()?;
    let nonce = random_bytes::<12>()?;
    let wrapped = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: key,
                aad: VAULT_KEY_AAD,
            },
        )
        .ok()?;
    Some(WrappedVaultKey {
        nonce: hex_encode(&nonce),
        wrapped: hex_encode(&wrapped),
    })
}

fn unwrap_vault_key(kek: &[u8], wrapped: &WrappedVaultKey) -> Option<Zeroizing<[u8; 32]>> {
    let nonce = hex_decode(&wrapped.nonce)?;
    let ciphertext = Zeroizing::new(hex_decode(&wrapped.wrapped)?);
    if nonce.len() != 12 || ciphertext.len() < 16 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(kek).ok()?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: VAULT_KEY_AAD,
            },
        )
        .ok()?;
    let plain = Zeroizing::new(plain);
    if plain.len() != 32 {
        return None;
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&plain);
    Some(key)
}

/// Novo `PinHash` Argon2id + chave do cofre embrulhada pela KEK.
fn new_pin_hash(pin: &str, vault_key: &[u8; 32]) -> Option<PinHash> {
    let salt = random_bytes::<16>()?;
    let material = derive_pin(pin, &salt)?;
    let wrapped = wrap_vault_key(&material[32..], vault_key)?;
    Some(PinHash {
        salt: hex_encode(&salt),
        hash: hex_encode(&material[..32]),
        kdf: PinKdf::Argon2id,
        vault: Some(wrapped),
    })
}

fn unwrap_with_pin(pin: &str, pin_hash: &PinHash) -> Option<Zeroizing<[u8; 32]>> {
    if pin_hash.kdf != PinKdf::Argon2id {
        return None;
    }
    let salt = hex_decode(&pin_hash.salt)?;
    if salt.len() < 8 {
        return None;
    }
    let material = derive_pin(pin, &salt)?;
    unwrap_vault_key(&material[32..], pin_hash.vault.as_ref()?)
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn chars(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn backoff_ms(failed: u32) -> Option<f64> {
    (failed >= MAX_FREE_ATTEMPTS).then(|| {
        (1000.0 * 2f64.powi((failed - MAX_FREE_ATTEMPTS).min(20) as i32)).min(MAX_BACKOFF_MS)
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockState {
    pub locked: bool,
    pub has_pin: bool,
    pub auto_lock_minutes: u32,
    pub auto_lock_options: Vec<u32>,
    pub lyrics_external: bool,
    pub unreadable: bool,
    pub pin_min: usize,
    pub pin_max: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<f64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_pin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<LockState>,
}

impl LockResult {
    fn err(msg: impl Into<String>) -> Self {
        Self {
            error: Some(msg.into()),
            ..Self::default()
        }
    }
}

const LOCKED_ERROR: &str = "Desbloqueie o app antes de alterar as preferências de segurança.";
const UNREADABLE_ERROR: &str = "As preferências de segurança não puderam ser lidas. Tente de novo, reinicie o app ou use a purga de pânico (apaga a sessão salva).";

pub struct Lock {
    path: PathBuf,
    settings: LockSettings,
    locked: bool,
    unreadable: bool,
    /// Chave do cofre derivada do PIN. Nunca é serializada; vive só enquanto
    /// o app está destravado.
    vault_key: Option<Zeroizing<[u8; 32]>>,
}

enum Check {
    Ok,
    Fail {
        error: Option<String>,
        retry_after_ms: Option<f64>,
    },
}

impl Lock {
    pub fn open(data_dir: &Path, legacy_dir: Option<&Path>) -> Self {
        let mut lock = Self {
            path: data_dir.join(SECURITY_FILE),
            settings: LockSettings::default(),
            locked: false,
            unreadable: false,
            vault_key: None,
        };
        lock.load();
        if !lock.unreadable && !lock.path.exists() && !crate::migration::done(data_dir) {
            if let Some(text) =
                legacy_dir.and_then(|d| read_electron_encrypted(d, ELECTRON_SECURITY_FILE))
            {
                if let Ok(s) = serde_json::from_str::<LockSettings>(&text) {
                    lock.settings = s.sanitize();
                    if let Err(e) = lock.save() {
                        tracing::warn!("segurança: importação do app Electron não gravada: {e}");
                    }
                }
            }
        }
        // SEC-06: com PIN, todo boot começa travado, mesmo com auto-lock 0.
        lock.locked = lock.unreadable || lock.settings.pin.is_some();
        lock
    }

    fn load(&mut self) {
        self.settings = LockSettings::default();
        self.unreadable = false;
        self.vault_key = None;
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                self.unreadable = true;
                return;
            }
        };
        let parsed = bytes
            .strip_prefix(MAGIC)
            .and_then(dpapi::unprotect)
            .and_then(|p| serde_json::from_slice::<LockSettings>(&p).ok());
        match parsed {
            Some(s) => self.settings = s.sanitize(),
            None => {
                self.unreadable = true;
                tracing::warn!("segurança: preferências ilegíveis; arquivo preservado");
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        if self.unreadable {
            return Err("As preferências de segurança não puderam ser lidas. Reinicie o app ou use a purga de pânico.".into());
        }
        let json = serde_json::to_vec(&self.settings).map_err(|e| e.to_string())?;
        let blob = dpapi::protect(&json)
            .ok_or("A proteção de credenciais do Windows (DPAPI) não está disponível.")?;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&blob);
        write_atomic(&self.path, &out).map_err(|e| e.to_string())
    }

    pub fn state(&self) -> LockState {
        LockState {
            locked: self.locked,
            has_pin: self.settings.pin.is_some(),
            auto_lock_minutes: self.settings.auto_lock_minutes,
            auto_lock_options: AUTO_LOCK_OPTIONS.to_vec(),
            lyrics_external: self.settings.lyrics_external,
            unreadable: self.unreadable,
            pin_min: PIN_MIN,
            pin_max: PIN_MAX,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn has_pin(&self) -> bool {
        self.settings.pin.is_some()
    }

    /// Cópia da chave do cofre. Retorna `None` quando bloqueado.
    pub fn vault_key(&self) -> Option<&[u8; 32]> {
        self.vault_key.as_deref()
    }

    pub fn has_vault_key(&self) -> bool {
        self.vault_key.is_some()
    }

    pub fn lyrics_external(&self) -> bool {
        self.settings.lyrics_external
    }

    pub fn auto_lock_minutes(&self) -> u32 {
        if self.settings.pin.is_some() {
            self.settings.auto_lock_minutes
        } else {
            0
        }
    }

    fn compare(&self, pin: &str) -> bool {
        let Some(stored) = &self.settings.pin else {
            return false;
        };
        if !(PIN_MIN_LEGACY..=PIN_MAX).contains(&chars(pin)) {
            return false;
        }
        let (Some(salt), Some(expected)) = (hex_decode(&stored.salt), hex_decode(&stored.hash))
        else {
            return false;
        };
        match stored.kdf {
            PinKdf::Scrypt => hash_pin(pin, &salt).is_some_and(|got| same(&got, &expected)),
            PinKdf::Argon2id => derive_pin(pin, &salt)
                .is_some_and(|material| expected.len() == 32 && same(&material[..32], &expected)),
        }
    }

    /// Cria a chave do cofre na primeira vez ou atualiza o hash legado.
    fn ensure_vault_key(&mut self, pin: &str) -> Result<(), String> {
        let Some(stored) = self.settings.pin.clone() else {
            return Ok(());
        };
        if stored.vault.is_some() {
            if stored.kdf != PinKdf::Argon2id {
                return Err("O cofre usa um PIN legado inválido. Redefina o PIN.".into());
            }
            let key = unwrap_with_pin(pin, &stored)
                .ok_or("Não foi possível abrir a chave do cofre com este PIN.")?;
            self.vault_key = Some(key);
            return Ok(());
        }

        // Configuração antiga (PIN só como hash): cria a chave e atualiza o
        // hash para Argon2id no mesmo commit.
        let key = random_vault_key().ok_or("Não foi possível gerar a chave do cofre.")?;
        let updated =
            new_pin_hash(pin, &key).ok_or("Não foi possível derivar a chave do cofre.")?;
        let snapshot = self.settings.clone();
        if let Some(p) = self.settings.pin.as_mut() {
            *p = updated;
        }
        if let Err(e) = self.save() {
            self.settings = snapshot;
            return Err(e);
        }
        self.vault_key = Some(key);
        Ok(())
    }

    fn check(&mut self, pin: &str, now: f64) -> Check {
        if now < self.settings.blocked_until {
            return Check::Fail {
                error: None,
                retry_after_ms: Some(self.settings.blocked_until - now),
            };
        }
        if self.compare(pin) {
            if self.settings.failed_attempts > 0 || self.settings.blocked_until > 0.0 {
                self.settings.failed_attempts = 0;
                self.settings.blocked_until = 0.0;
                let _ = self.save();
            }
            return Check::Ok;
        }
        self.settings.failed_attempts += 1;
        let retry = backoff_ms(self.settings.failed_attempts);
        if let Some(ms) = retry {
            self.settings.blocked_until = now + ms;
        }
        let _ = self.save();
        Check::Fail {
            error: Some("PIN incorreto.".into()),
            retry_after_ms: retry,
        }
    }

    fn commit(&mut self, mutate: impl FnOnce(&mut LockSettings)) -> LockResult {
        let snapshot = self.settings.clone();
        mutate(&mut self.settings);
        if let Err(e) = self.save() {
            self.settings = snapshot;
            return LockResult::err(e);
        }
        LockResult {
            success: true,
            state: Some(self.state()),
            ..LockResult::default()
        }
    }

    pub fn lock(&mut self) -> LockResult {
        if self.settings.pin.is_none() {
            return LockResult::err("Defina um PIN antes de bloquear.");
        }
        self.locked = true;
        self.vault_key = None;
        LockResult {
            success: true,
            ..LockResult::default()
        }
    }

    pub fn lock_if_enabled(&mut self) -> bool {
        if !self.locked && self.settings.pin.is_some() && self.settings.auto_lock_minutes > 0 {
            self.locked = true;
            self.vault_key = None;
            return true;
        }
        false
    }

    pub fn unlock(&mut self, pin: &str, now: f64) -> LockResult {
        if self.unreadable {
            return LockResult::err(UNREADABLE_ERROR);
        }
        match self.check(pin, now) {
            Check::Ok => {
                if let Err(e) = self.ensure_vault_key(pin) {
                    return LockResult::err(e);
                }
                self.locked = false;
                LockResult {
                    success: true,
                    ..LockResult::default()
                }
            }
            Check::Fail {
                error,
                retry_after_ms,
            } => LockResult {
                error,
                retry_after_ms,
                ..LockResult::default()
            },
        }
    }

    /// Verifica o PIN e contabiliza tentativas sem destravar nem obter a chave.
    pub fn verify_pin(&mut self, pin: &str, now: f64) -> LockResult {
        if self.unreadable {
            return LockResult::err(UNREADABLE_ERROR);
        }
        if self.settings.pin.is_none() {
            return LockResult {
                success: true,
                state: Some(self.state()),
                ..LockResult::default()
            };
        }
        match self.check(pin, now) {
            Check::Ok => LockResult {
                success: true,
                ..LockResult::default()
            },
            Check::Fail {
                error,
                retry_after_ms,
            } => LockResult {
                error,
                retry_after_ms,
                ..LockResult::default()
            },
        }
    }

    pub fn retry_load(&mut self) -> LockResult {
        if !self.unreadable {
            return LockResult {
                success: true,
                state: Some(self.state()),
                ..LockResult::default()
            };
        }
        self.load();
        if self.unreadable {
            return LockResult::err(UNREADABLE_ERROR);
        }
        self.locked = self.settings.pin.is_some();
        LockResult {
            success: true,
            state: Some(self.state()),
            ..LockResult::default()
        }
    }

    pub fn set_pin(&mut self, pin: &str, current: &str, now: f64) -> LockResult {
        if self.locked {
            return LockResult::err(LOCKED_ERROR);
        }
        if !(PIN_MIN..=PIN_MAX).contains(&chars(pin)) {
            return LockResult::err(format!(
                "O PIN deve ter de {PIN_MIN} a {PIN_MAX} caracteres."
            ));
        }
        if self.settings.pin.is_some() {
            if let Check::Fail {
                error,
                retry_after_ms,
            } = self.check(current, now)
            {
                return LockResult {
                    error: Some(error.unwrap_or_else(|| "PIN atual incorreto.".into())),
                    retry_after_ms,
                    ..LockResult::default()
                };
            }
        }
        let existing_key = if self.settings.pin.is_some() {
            match self.vault_key.clone() {
                Some(key) => Some(key),
                None => self
                    .settings
                    .pin
                    .as_ref()
                    .and_then(|p| unwrap_with_pin(current, p)),
            }
        } else {
            None
        };
        let Some(key) = existing_key.or_else(random_vault_key) else {
            return LockResult::err("Não foi possível gerar a chave do cofre.");
        };
        let Some(updated) = new_pin_hash(pin, &key) else {
            return LockResult::err("Não foi possível gerar o PIN.");
        };
        let res = self.commit(|s| s.pin = Some(updated));
        if res.success {
            self.vault_key = Some(key);
        }
        res
    }

    pub fn remove_pin(&mut self, current: &str, now: f64) -> LockResult {
        if self.unreadable {
            return LockResult::err(UNREADABLE_ERROR);
        }
        if self.settings.pin.is_none() {
            return LockResult {
                success: true,
                state: Some(self.state()),
                ..LockResult::default()
            };
        }
        if let Check::Fail {
            error,
            retry_after_ms,
        } = self.check(current, now)
        {
            return LockResult {
                error: Some(error.unwrap_or_else(|| "PIN atual incorreto.".into())),
                retry_after_ms,
                ..LockResult::default()
            };
        }
        if self.settings.pin.is_some() {
            let has_wrapped = self
                .settings
                .pin
                .as_ref()
                .is_some_and(|p| p.vault.is_some());
            if has_wrapped && self.vault_key.is_none() {
                return LockResult::err(LOCKED_ERROR);
            }
        }
        let out = self.commit(|s| {
            s.pin = None;
            s.auto_lock_minutes = 0;
        });
        if out.success {
            self.locked = false;
            self.vault_key = None;
        }
        out
    }

    pub fn set_auto_lock(&mut self, minutes: u32, current: &str, now: f64) -> LockResult {
        if self.locked {
            return LockResult::err(LOCKED_ERROR);
        }
        if !AUTO_LOCK_OPTIONS.contains(&minutes) {
            return LockResult::err("Valor inválido.");
        }
        if minutes > 0 && self.settings.pin.is_none() {
            return LockResult::err("Defina um PIN antes de ativar o bloqueio automático.");
        }
        let cur = self.settings.auto_lock_minutes;
        if self.settings.pin.is_some() && cur > 0 && (minutes == 0 || minutes > cur) {
            if let Check::Fail {
                error,
                retry_after_ms,
            } = self.check(current, now)
            {
                return LockResult {
                    needs_pin: true,
                    error: Some(error.unwrap_or_else(|| "Digite o PIN para desligar.".into())),
                    retry_after_ms,
                    ..LockResult::default()
                };
            }
        }
        self.commit(|s| s.auto_lock_minutes = minutes)
    }

    pub fn set_lyrics_external(&mut self, enabled: bool) -> LockResult {
        if self.locked {
            return LockResult::err(LOCKED_ERROR);
        }
        self.commit(|s| s.lyrics_external = enabled)
    }

    pub fn wipe(&mut self) -> bool {
        let mut ok = true;
        let dir = self
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        if let Err(e) = shred_file(&dir.join(ELECTRON_SECURITY_FILE)) {
            ok = false;
            tracing::warn!("segurança: falha ao apagar credencial legada: {e}");
        }
        let names: Vec<PathBuf> = match fs::read_dir(&dir) {
            Ok(rd) => {
                let mut names = Vec::new();
                for entry in rd {
                    match entry {
                        Ok(entry) => {
                            let p = entry.path();
                            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            if n == SECURITY_FILE
                                || (n.starts_with(&format!("{SECURITY_FILE}."))
                                    && n.ends_with(".tmp"))
                            {
                                names.push(p);
                            }
                        }
                        Err(e) => {
                            ok = false;
                            tracing::warn!("segurança: entrada não lida no wipe: {e}");
                        }
                    }
                }
                names
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                ok = false;
                tracing::warn!("segurança: wipe não pôde listar a pasta: {e}");
                Vec::new()
            }
        };
        for p in names {
            ok &= shred_file(&p).is_ok();
        }
        if ok {
            self.settings = LockSettings::default();
            self.unreadable = false;
            self.locked = false;
            self.vault_key = None;
            crate::migration::mark_done(&dir);
        } else {
            // SEC: purga incompleta não pode destravar a tela. Sem PIN não há
            // como manter o bloqueio; nesse caso o chamador ainda vê o erro.
            self.vault_key = None;
            self.locked = self.settings.pin.is_some() || self.unreadable;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_google_and_youtube_https() {
        assert!(is_external_open_allowed(
            "https://music.youtube.com/playlist?list=PL123"
        ));
        assert!(is_external_open_allowed(
            "https://www.youtube.com/watch?v=abc"
        ));
        assert!(!is_external_open_allowed("http://music.youtube.com/"));
        assert!(!is_external_open_allowed("https://evil.com/"));
        assert!(!is_external_open_allowed(
            "https://music.youtube.com.evil.com/"
        ));
        assert!(!is_external_open_allowed(
            "https://user:pw@music.youtube.com/"
        ));
        assert!(!is_external_open_allowed("javascript:alert(1)"));
    }

    #[test]
    fn blocks_redirectors_even_encoded() {
        // SEC-17: ponto, `..`, barra invertida e barra codificada.
        for url in [
            "https://www.youtube.com/%2E/redirect?q=x",
            "https://www.youtube.com/watch/%2E%2E/redirect?q=x",
            "https://www.youtube.com/%2E%2Fredirect?q=x",
            "https://www.youtube.com/%5Credirect?q=x",
            "https://www.youtube.com/attribution_link/?u=x",
        ] {
            assert!(!is_external_open_allowed(url), "{url}");
        }
        assert!(is_external_open_allowed(
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
        ));
        assert_eq!(normalize_path("/a//./b/../c\\d"), "/a/c/d");
        assert!(!is_external_open_allowed(
            "https://www.youtube.com/redirect?q=https://evil.com"
        ));
        assert!(!is_external_open_allowed(
            "https://www.youtube.com/%72edirect?q=x"
        ));
        assert!(!is_external_open_allowed(
            "https://www.youtube.com//redirect?q=x"
        ));
        assert!(!is_external_open_allowed(
            "https://www.youtube.com/attribution_link?u=x"
        ));
        assert!(!is_external_open_allowed(
            "https://www.google.com/url?q=https://evil.com"
        ));
        assert!(!is_external_open_allowed(
            "https://www.google.com/%2F%2Furl?q=x"
        ));
        assert!(!is_external_open_allowed("https://www.youtube.com/%zz"));
        assert!(is_external_open_allowed(
            "https://support.google.com/youtube"
        ));
    }

    #[test]
    fn backoff_schedule() {
        assert_eq!(backoff_ms(4), None);
        assert_eq!(backoff_ms(5), Some(1000.0));
        assert_eq!(backoff_ms(6), Some(2000.0));
        assert_eq!(backoff_ms(13), Some(256_000.0));
        assert_eq!(backoff_ms(14), Some(300_000.0));
        assert_eq!(backoff_ms(999), Some(300_000.0));
    }

    #[test]
    fn scrypt_matches_node() {
        let salt = hex_decode("000102030405060708090a0b0c0d0e0f").unwrap();
        assert_eq!(hex_encode(&hash_pin("123456", &salt).unwrap()), NODE_VECTOR);
    }
    const NODE_VECTOR: &str = include_str!("../../../tests/fixtures/scrypt-node.txt");

    #[cfg(windows)]
    #[test]
    fn pin_flow_backoff_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Lock::open(dir.path(), None);
        assert!(!l.is_locked() && !l.state().has_pin);
        assert!(!l.lock().success, "sem PIN não bloqueia");
        assert!(!l.set_pin("1234567", "", 0.0).success, "curto demais");
        assert!(l.set_pin("12345678", "", 0.0).success);
        assert!(
            !l.set_pin("abcdef", "errado", 0.0).success,
            "trocar exige o atual"
        );
        assert!(l.set_auto_lock(5, "", 0.0).success, "ligar é livre");
        assert!(l.set_auto_lock(1, "", 0.0).success, "diminuir é livre");
        let r = l.set_auto_lock(15, "", 0.0);
        assert!(!r.success && r.needs_pin, "aumentar exige PIN");
        let mut l = Lock::open(dir.path(), None);
        assert!(l.is_locked());
        assert!(l.unlock("12345678", 0.0).success && !l.is_locked());
        l.lock();
        for i in 1..=4 {
            let r = l.unlock("00000000", 0.0);
            assert!(
                !r.success && r.retry_after_ms.is_none(),
                "erro {i} sem espera"
            );
        }
        let r = l.unlock("00000000", 10.0);
        assert_eq!(r.retry_after_ms, Some(1000.0), "5º erro começa a espera");
        let r = l.unlock("12345678", 500.0);
        assert!(
            !r.success && r.retry_after_ms == Some(510.0),
            "PIN certo durante a espera não entra"
        );
        let r = l.unlock("00000000", 2000.0);
        assert_eq!(r.retry_after_ms, Some(2000.0), "6º erro dobra");
        let mut l = Lock::open(dir.path(), None);
        assert!(
            !l.unlock("12345678", 3000.0).success,
            "ainda bloqueado pela espera"
        );
        assert!(l.unlock("12345678", 5000.0).success);
        assert!(l.remove_pin("12345678", 5000.0).success);
        assert_eq!(l.state().auto_lock_minutes, 0);
        assert!(l.wipe());
        assert!(!dir.path().join(SECURITY_FILE).exists());
    }

    #[cfg(windows)]
    #[test]
    fn boot_locked_even_without_auto_lock() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Lock::open(dir.path(), None);
        assert!(l.set_pin("12345678", "", 0.0).success);
        assert_eq!(l.state().auto_lock_minutes, 0);
        drop(l);

        let mut l = Lock::open(dir.path(), None);
        assert!(l.is_locked(), "PIN sozinho trava o boot");
        assert!(!l.has_vault_key());
        let r = l.unlock("00000000", 0.0);
        assert!(!r.success && !l.has_vault_key());
        assert!(l.unlock("12345678", 0.0).success);
        assert!(l.has_vault_key());
        l.lock();
        assert!(l.is_locked() && !l.has_vault_key());
    }

    #[cfg(windows)]
    #[test]
    fn pin_uses_argon2id_and_wraps_vault_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Lock::open(dir.path(), None);
        assert!(l.set_pin("12345678", "", 0.0).success);
        let pin = l.settings.pin.as_ref().unwrap();
        assert_eq!(pin.kdf, PinKdf::Argon2id);
        assert!(pin.vault.is_some());
        assert!(l.has_vault_key());
        let key = *l.vault_key().unwrap();
        assert_ne!(key, [0u8; 32]);

        let saved = fs::read(dir.path().join(SECURITY_FILE)).unwrap();
        assert!(saved.starts_with(MAGIC));
        assert!(!String::from_utf8_lossy(&saved).contains("12345678"));
    }

    #[cfg(windows)]
    #[test]
    fn legacy_pin_hash_upgrades_and_creates_vault_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Lock::open(dir.path(), None);
        let salt = [1u8; 16];
        let hash = hash_pin("123456", &salt).unwrap();
        l.settings.pin = Some(PinHash {
            salt: hex_encode(&salt),
            hash: hex_encode(&hash),
            kdf: PinKdf::Scrypt,
            vault: None,
        });
        l.save().unwrap();
        drop(l);

        let mut l = Lock::open(dir.path(), None);
        assert!(l.is_locked());
        assert!(l.unlock("123456", 0.0).success);
        let pin = l.settings.pin.as_ref().unwrap();
        assert_eq!(pin.kdf, PinKdf::Argon2id, "hash legado atualizado");
        assert!(pin.vault.is_some(), "chave do cofre criada no unlock");
        assert!(l.has_vault_key());
    }

    #[test]
    fn legacy_settings_deserialize_without_new_fields() {
        let settings: LockSettings = serde_json::from_str(
            r#"{"autoLockMinutes":1,"pin":{"salt":"00112233445566778899aabbccddeeff","hash":"00"}}"#,
        )
        .unwrap();
        let pin = settings.pin.unwrap();
        assert_eq!(pin.kdf, PinKdf::Scrypt);
        assert!(pin.vault.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn remove_pin_clears_vault_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Lock::open(dir.path(), None);
        assert!(l.set_pin("12345678", "", 0.0).success);
        assert!(l.has_vault_key());
        assert!(l.remove_pin("12345678", 0.0).success);
        assert!(!l.state().has_pin);
        assert!(!l.has_vault_key());
        assert!(!l.is_locked());
    }

    #[cfg(windows)]
    #[test]
    fn wipe_shreds_legacy_pin_and_marks_migration() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(ELECTRON_SECURITY_FILE), b"pin antigo").unwrap();
        let mut lock = Lock::open(dir.path(), None);
        assert!(lock.wipe());
        assert!(!dir.path().join(ELECTRON_SECURITY_FILE).exists());
        assert!(crate::migration::done(dir.path()));
    }

    #[cfg(windows)]
    #[test]
    fn failed_wipe_keeps_lock_and_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(SECURITY_FILE)).unwrap();
        let mut lock = Lock::open(dir.path(), None);
        assert!(lock.is_locked());
        assert!(!lock.wipe());
        assert!(lock.is_locked());
        assert!(dir.path().join(SECURITY_FILE).is_dir());
        assert!(!crate::migration::done(dir.path()));
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_file_opens_locked_and_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(SECURITY_FILE), b"YMS1lixo").unwrap();
        let mut l = Lock::open(dir.path(), None);
        assert!(l.is_locked() && l.state().unreadable);
        assert!(!l.remove_pin("qualquer", 0.0).success);
        assert!(!l.set_lyrics_external(false).success);
        assert_eq!(
            fs::read(dir.path().join(SECURITY_FILE)).unwrap(),
            b"YMS1lixo"
        );
        assert!(!l.retry_load().success);
    }
}
