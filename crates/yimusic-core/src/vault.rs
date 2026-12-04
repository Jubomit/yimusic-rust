use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde_json::Value;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::util::write_atomic;

pub const VAULT_FILE: &str = "vault.rs.enc";
pub const ELECTRON_VAULT_FILE: &str = "vault.enc";
pub const ELECTRON_LOCAL_STATE: &str = "Local State";
/// Cofre legado: apenas DPAPI (sem PIN).
const MAGIC_V1: &[u8; 4] = b"YMV1";
/// Cofre com chave mestra embrulhada pelo PIN.
const MAGIC_V2: &[u8; 4] = b"YMV2";
const AAD_V2: &[u8] = b"YiMusic vault v2";

const AUTH_COOKIE_MARKERS: [&str; 5] = [
    "SAPISID",
    "__Secure-3PAPISID",
    "__Secure-1PAPISID",
    "SID",
    "LOGIN_INFO",
];

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("criptografia do Windows indisponível")]
    Crypto,
    #[error("cofre ilegível")]
    Unreadable,
    #[error("cofre protegido por PIN; desbloqueie o app")]
    Locked,
    #[error("sessão inválida")]
    InvalidSession,
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultKind {
    Missing,
    /// Cofre antigo, somente DPAPI. Continua legível sem PIN.
    Legacy,
    /// Cofre cifrado com chave mestra embrulhada pelo PIN.
    PinProtected,
}

#[derive(Clone, PartialEq)]
pub enum Session {
    Cookie(Zeroizing<String>),
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Session::Cookie(_) => f.write_str("Session::Cookie(<redigido>)"),
        }
    }
}

impl Session {
    pub fn parse(text: &str) -> Option<Self> {
        looks_authenticated(text).then(|| Session::Cookie(Zeroizing::new(text.to_owned())))
    }

    pub fn from_cookie(cookie: impl Into<String>) -> Self {
        Session::Cookie(Zeroizing::new(cookie.into()))
    }

    fn serialize(&self) -> &str {
        match self {
            Session::Cookie(c) => c.as_str(),
        }
    }

    pub fn cookie(&self) -> Option<&str> {
        match self {
            Session::Cookie(c) => Some(c.as_str()),
        }
    }
}

pub fn looks_authenticated(cookie: &str) -> bool {
    AUTH_COOKIE_MARKERS.iter().any(|name| {
        cookie.split(';').any(|pair| {
            pair.trim_start()
                .split_once('=')
                .is_some_and(|(k, v)| k == *name && !v.is_empty())
        })
    })
}

#[cfg(windows)]
pub(crate) mod dpapi {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn run(input: &[u8], protect: bool) -> Option<Vec<u8>> {
        let len = u32::try_from(input.len()).ok()?;
        let data_in = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: ponteiros válidos durante a chamada; a saída é liberada com LocalFree logo abaixo
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &data_in,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &data_in,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            }
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        // SAFETY: o Windows devolveu cbData bytes válidos em pbData
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        // SAFETY: memória alocada pelo próprio CryptProtectData/CryptUnprotectData
        unsafe { LocalFree(out.pbData.cast()) };
        Some(bytes)
    }

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, false)
    }
}

#[cfg(not(windows))]
pub(crate) mod dpapi {
    pub fn protect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
    pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

pub fn read_electron_vault(dir: &Path) -> Option<Session> {
    Session::parse(&read_electron_encrypted(dir, ELECTRON_VAULT_FILE)?)
}

pub(crate) fn read_electron_encrypted(dir: &Path, file: &str) -> Option<Zeroizing<String>> {
    let blob = fs::read(dir.join(file)).ok()?;
    let state: Value =
        serde_json::from_slice(&fs::read(dir.join(ELECTRON_LOCAL_STATE)).ok()?).ok()?;
    let key_b64 = state.pointer("/os_crypt/encrypted_key")?.as_str()?;
    let key_dpapi = base64::engine::general_purpose::STANDARD
        .decode(key_b64)
        .ok()?;
    let key = dpapi::unprotect(key_dpapi.strip_prefix(b"DPAPI")?)?;
    decrypt_v10(&key, &blob)
}

fn decrypt_v10(key: &[u8], blob: &[u8]) -> Option<Zeroizing<String>> {
    let rest = blob.strip_prefix(b"v10")?;
    if key.len() != 32 || rest.len() < 12 + 16 {
        return None;
    }
    let (nonce, ct) = rest.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let plain = cipher.decrypt(Nonce::from_slice(nonce), ct).ok()?;
    std::str::from_utf8(&plain)
        .ok()
        .map(|s| Zeroizing::new(s.to_owned()))
}

fn read_raw(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
    match fs::read(path) {
        Ok(b) => Ok(Some(Zeroizing::new(b))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn kind_of(bytes: &[u8]) -> Result<VaultKind, VaultError> {
    if bytes.starts_with(MAGIC_V1) {
        Ok(VaultKind::Legacy)
    } else if bytes.starts_with(MAGIC_V2) {
        Ok(VaultKind::PinProtected)
    } else {
        Err(VaultError::Unreadable)
    }
}

fn decrypt_v1(blob: &[u8]) -> Result<Option<Session>, VaultError> {
    let plain = Zeroizing::new(dpapi::unprotect(blob).ok_or(VaultError::Unreadable)?);
    let text = std::str::from_utf8(&plain).map_err(|_| VaultError::Unreadable)?;
    Session::parse(text).map(Some).ok_or(VaultError::Unreadable)
}

fn decrypt_v2(blob: &[u8], key: &[u8; 32]) -> Result<Option<Session>, VaultError> {
    let plain = Zeroizing::new(dpapi::unprotect(blob).ok_or(VaultError::Unreadable)?);
    if plain.len() < 12 + 16 {
        return Err(VaultError::Unreadable);
    }
    let (nonce, ciphertext) = plain.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| VaultError::Unreadable)?;
    let opened = cipher
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: AAD_V2,
            },
        )
        .map_err(|_| VaultError::Unreadable)?;
    let opened = Zeroizing::new(opened);
    let text = std::str::from_utf8(&opened).map_err(|_| VaultError::Unreadable)?;
    Session::parse(text).map(Some).ok_or(VaultError::Unreadable)
}

fn dpapi_with_magic(magic: &[u8; 4], plain: &[u8]) -> Result<Vec<u8>, VaultError> {
    let blob = dpapi::protect(plain).ok_or(VaultError::Crypto)?;
    let mut out = Vec::with_capacity(magic.len() + blob.len());
    out.extend_from_slice(magic);
    out.extend_from_slice(&blob);
    Ok(out)
}

pub struct Vault {
    path: PathBuf,
}

impl Vault {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(VAULT_FILE),
        }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn mark_migration_done(&self) {
        if let Some(dir) = self.path.parent() {
            crate::migration::mark_done(dir);
        }
    }

    pub fn kind(&self) -> Result<VaultKind, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(VaultKind::Missing);
        };
        kind_of(&bytes)
    }

    /// Lê apenas o cofre legado (DPAPI). Um cofre protegido por PIN devolve
    /// [`VaultError::Locked`] e exige [`Vault::load_with_key`].
    pub fn load(&self) -> Result<Option<Session>, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(None);
        };
        match kind_of(&bytes)? {
            VaultKind::Legacy => decrypt_v1(&bytes[MAGIC_V1.len()..]),
            VaultKind::PinProtected => Err(VaultError::Locked),
            VaultKind::Missing => Ok(None),
        }
    }

    pub fn load_with_key(&self, key: &[u8; 32]) -> Result<Option<Session>, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(None);
        };
        match kind_of(&bytes)? {
            VaultKind::PinProtected => decrypt_v2(&bytes[MAGIC_V2.len()..], key),
            VaultKind::Legacy => Err(VaultError::Locked),
            VaultKind::Missing => Ok(None),
        }
    }

    /// Grava o cofre legado, sem PIN. Use apenas quando não há PIN configurado.
    /// Um cofre já protegido por PIN devolve [`VaultError::Locked`]; o downgrade
    /// só existe em [`Vault::downgrade_to_legacy`], depois de verificar o PIN.
    pub fn save(&self, session: &Session) -> Result<(), VaultError> {
        if self.kind()? == VaultKind::PinProtected {
            return Err(VaultError::Locked);
        }
        self.save_legacy(session)
    }

    fn save_legacy(&self, session: &Session) -> Result<(), VaultError> {
        let text = session.serialize();
        if Session::parse(text).is_none() {
            return Err(VaultError::InvalidSession);
        }
        let out = dpapi_with_magic(MAGIC_V1, text.as_bytes())?;
        write_atomic(&self.path, &out)?;
        Ok(())
    }

    pub fn save_with_key(&self, session: &Session, key: &[u8; 32]) -> Result<(), VaultError> {
        let text = session.serialize();
        if Session::parse(text).is_none() {
            return Err(VaultError::InvalidSession);
        }
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| VaultError::Crypto)?;
        let mut nonce = [0u8; 12];
        getrandom::getrandom(&mut nonce).map_err(|_| VaultError::Crypto)?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: text.as_bytes(),
                    aad: AAD_V2,
                },
            )
            .map_err(|_| VaultError::Crypto)?;
        let mut plain = Zeroizing::new(Vec::with_capacity(nonce.len() + ciphertext.len()));
        plain.extend_from_slice(&nonce);
        plain.extend_from_slice(&ciphertext);
        let out = dpapi_with_magic(MAGIC_V2, &plain)?;
        write_atomic(&self.path, &out)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), VaultError> {
        if let Some(dir) = self.path.parent() {
            crate::migration::mark_done(dir);
            // O cofre legado (app Electron) pode estar na mesma pasta no release.
            let _ = shred_file(&dir.join(ELECTRON_VAULT_FILE));
        }
        // SEC-22: cópia do cofre esquecida por crash no meio de um save. Tenta
        // tudo e devolve a primeira falha (o cofre principal também é tentado).
        let mut first_err = None;
        match crate::util::temp_siblings(&self.path) {
            Ok(temps) => {
                for tmp in temps {
                    if let Err(e) = shred_file(&tmp) {
                        first_err.get_or_insert(e);
                    }
                }
            }
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
        if let Err(e) = shred_file(&self.path) {
            first_err.get_or_insert(e);
        }
        match first_err {
            Some(e) => Err(e.into()),
            None => Ok(()),
        }
    }

    /// Migração explícita do cofre legado para o envelope com PIN.
    pub fn migrate_to_pin(&self, key: &[u8; 32]) -> Result<Option<Session>, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(None);
        };
        match kind_of(&bytes)? {
            VaultKind::PinProtected => self.load_with_key(key),
            VaultKind::Legacy => {
                let session = decrypt_v1(&bytes[MAGIC_V1.len()..])?;
                if let Some(session) = &session {
                    self.save_with_key(session, key)?;
                }
                Ok(session)
            }
            VaultKind::Missing => Ok(None),
        }
    }

    /// Reverte o envelope com PIN para o cofre legado DPAPI. Só deve ser usado
    /// depois de verificar o PIN, antes de removê-lo.
    pub fn downgrade_to_legacy(&self, key: &[u8; 32]) -> Result<Option<Session>, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(None);
        };
        match kind_of(&bytes)? {
            VaultKind::PinProtected => {
                let session = decrypt_v2(&bytes[MAGIC_V2.len()..], key)?;
                if let Some(session) = &session {
                    self.save_legacy(session)?;
                }
                Ok(session)
            }
            VaultKind::Legacy => decrypt_v1(&bytes[MAGIC_V1.len()..]),
            VaultKind::Missing => Ok(None),
        }
    }

    /// Remove cópias legadas que ficam ao lado do cofre novo. Usado depois de
    /// criar o envelope com PIN, para o arquivo DPAPI antigo não sobreviver.
    pub fn shred_sibling_electron_credentials(&self) -> bool {
        let Some(dir) = self.path.parent() else {
            return false;
        };
        let mut ok = true;
        for name in [
            ELECTRON_VAULT_FILE,
            ELECTRON_LOCAL_STATE,
            crate::security::ELECTRON_SECURITY_FILE,
        ] {
            if let Err(e) = shred_file(&dir.join(name)) {
                ok = false;
                tracing::warn!("falha ao apagar credencial legada {name}: {e}");
            }
        }
        ok
    }

    pub fn migrate_from_electron(&self, legacy_dir: &Path) -> Option<Session> {
        if self.exists() {
            return None;
        }
        if self.path.parent().is_some_and(crate::migration::done) {
            tracing::info!("migração já concluída; cofre do app Electron ignorado");
            return None;
        }
        let session = read_electron_vault(legacy_dir)?;
        match self.save(&session) {
            Ok(()) => {
                // O cofre antigo não pode continuar legível por DPAPI depois
                // que a sessão foi importada. Falha aqui é reportada, mas não
                // invalida a sessão já gravada.
                self.shred_imported_electron(legacy_dir);
                tracing::info!("sessão do app Electron importada para o cofre");
                Some(session)
            }
            Err(e) => {
                tracing::warn!("falha ao gravar sessão importada: {e}");
                None
            }
        }
    }

    pub fn migrate_from_electron_with_key(
        &self,
        legacy_dir: &Path,
        key: &[u8; 32],
    ) -> Result<Option<Session>, VaultError> {
        if self.exists() || self.path.parent().is_some_and(crate::migration::done) {
            return Ok(None);
        }
        let Some(session) = read_electron_vault(legacy_dir) else {
            return Ok(None);
        };
        self.save_with_key(&session, key)?;
        // O cofre antigo não pode continuar legível por DPAPI depois que o
        // envelope com PIN foi criado.
        self.shred_imported_electron(legacy_dir);
        tracing::info!("sessão do app Electron importada e selada com o PIN");
        Ok(Some(session))
    }

    /// Apaga o cofre Electron importado só quando ele mora na pasta deste
    /// cofre (o release usa a mesma pasta do app Electron). Uma pasta legada
    /// externa (debug/E2E com `YIMUSIC_LEGACY_DIR`) é de outro app e só é
    /// lida: apagar ali derrubava a sessão do app instalado. O marcador de
    /// migração já impede reimportar depois de um `clear`.
    fn shred_imported_electron(&self, legacy_dir: &Path) {
        let own = self
            .path
            .parent()
            .is_some_and(|dir| same_dir(dir, legacy_dir));
        if !own {
            tracing::info!("cofre do app Electron em pasta externa: mantido intacto");
            return;
        }
        for name in [ELECTRON_VAULT_FILE, ELECTRON_LOCAL_STATE] {
            if let Err(e) = shred_file(&legacy_dir.join(name)) {
                tracing::warn!("falha ao apagar credencial legada {name}: {e}");
            }
        }
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Melhor esforço de remoção de um arquivo de credencial.
///
/// A sobrescrita só alcança o arquivo lógico. Em SSD/NTFS com wear leveling,
/// journal/USN e cópias de sombra, os clusters originais podem continuar
/// recuperáveis. Este procedimento **não** apaga clusters físicos e não é um
/// shred forense. Para proteção em repouso confie em BitLocker/EFS e na
/// criptografia do cofre (DPAPI + AES-256-GCM).
pub fn shred_file(path: &Path) -> std::io::Result<()> {
    let size = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if size > 0 {
        if let Ok(mut f) = fs::OpenOptions::new().write(true).open(path) {
            let fill = vec![0u8; size as usize];
            for byte in [0xFFu8, 0x00] {
                let _ = f.seek(SeekFrom::Start(0));
                let _ = f
                    .write_all(&vec![byte; fill.len()])
                    .and_then(|_| f.sync_all());
            }
        }
    }
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(text: &str) -> Session {
        Session::from_cookie(text)
    }

    #[test]
    fn parses_cookie_and_rejects_oauth() {
        assert!(Session::parse("SAPISID=abc; SID=x").is_some());
        assert!(Session::parse("PREF=1; VISITOR=2").is_none());
        assert!(Session::parse("SAPISID=").is_none());
        assert!(Session::parse(r#"{"type":"oauth","tokens":{"access_token":"t"}}"#).is_none());
    }

    #[test]
    fn debug_never_leaks_session() {
        let s = cookie("SAPISID=segredo");
        assert!(!format!("{s:?}").contains("segredo"));
    }

    #[test]
    fn v10_roundtrip_and_tamper() {
        let key = [7u8; 32];
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [1u8; 12];
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), b"SAPISID=a".as_ref())
            .unwrap();
        let mut blob = b"v10".to_vec();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        assert_eq!(
            decrypt_v10(&key, &blob).as_deref().map(String::as_str),
            Some("SAPISID=a")
        );
        *blob.last_mut().unwrap() ^= 1;
        assert_eq!(decrypt_v10(&key, &blob), None);
        assert_eq!(
            decrypt_v10(&key, b"v11xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_vault_roundtrip_and_shred() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        assert!(v.load().unwrap().is_none());
        assert_eq!(v.kind().unwrap(), VaultKind::Missing);
        assert!(v.save(&cookie("PREF=1")).is_err());
        v.save(&cookie("SAPISID=abc; SID=1")).unwrap();
        assert_eq!(v.kind().unwrap(), VaultKind::Legacy);
        let raw = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(raw.starts_with(MAGIC_V1));
        assert!(!String::from_utf8_lossy(&raw).contains("SAPISID"));
        assert_eq!(
            v.load().unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        v.clear().unwrap();
        assert!(!v.exists());
        v.clear().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn pin_vault_roundtrip_requires_key() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        let key = [9u8; 32];
        let wrong = [8u8; 32];
        v.save_with_key(&cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        assert_eq!(v.kind().unwrap(), VaultKind::PinProtected);
        assert!(matches!(v.load(), Err(VaultError::Locked)));
        assert!(matches!(
            v.load_with_key(&wrong),
            Err(VaultError::Unreadable)
        ));
        assert_eq!(
            v.load_with_key(&key).unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        let raw = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(raw.starts_with(MAGIC_V2));
        assert!(!String::from_utf8_lossy(&raw).contains("SAPISID"));
        assert!(!String::from_utf8_lossy(&raw).contains("YMV1"));
    }

    #[cfg(windows)]
    #[test]
    fn legacy_save_refuses_to_downgrade_pin_vault() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        let key = [2u8; 32];
        v.save_with_key(&cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let before = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(matches!(
            v.save(&cookie("SAPISID=troca; SID=2")),
            Err(VaultError::Locked)
        ));
        assert_eq!(fs::read(dir.path().join(VAULT_FILE)).unwrap(), before);
        assert_eq!(v.kind().unwrap(), VaultKind::PinProtected);
    }

    #[cfg(windows)]
    #[test]
    fn legacy_vault_migrates_explicitly_to_pin() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        v.save(&cookie("SAPISID=abc; SID=1")).unwrap();
        let key = [4u8; 32];
        assert_eq!(
            v.migrate_to_pin(&key).unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        assert_eq!(v.kind().unwrap(), VaultKind::PinProtected);
        assert!(matches!(v.load(), Err(VaultError::Locked)));
        assert_eq!(
            v.load_with_key(&key).unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        assert_eq!(
            v.downgrade_to_legacy(&key).unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        assert_eq!(v.kind().unwrap(), VaultKind::Legacy);
    }

    #[cfg(windows)]
    #[test]
    fn clear_shreds_legacy_vault_and_marks_migration() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join(ELECTRON_VAULT_FILE);
        fs::write(&legacy, b"cofre antigo").unwrap();
        let v = Vault::new(dir.path());
        v.clear().unwrap();
        assert!(!legacy.exists());
        assert!(crate::migration::done(dir.path()));
    }

    #[cfg(windows)]
    #[test]
    fn migration_marker_blocks_legacy_import() {
        let data = tempfile::tempdir().unwrap();
        crate::migration::mark_done(data.path());
        let legacy = tempfile::tempdir().unwrap();
        fs::write(legacy.path().join(ELECTRON_VAULT_FILE), b"x").unwrap();
        assert!(Vault::new(data.path())
            .migrate_from_electron(legacy.path())
            .is_none());
    }

    #[cfg(windows)]
    fn write_electron_fixture(legacy: &Path) {
        let key = [7u8; 32];
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [3u8; 12];
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), b"SAPISID=abc; SID=1".as_ref())
            .unwrap();
        let mut blob = b"v10".to_vec();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        fs::write(legacy.join(ELECTRON_VAULT_FILE), blob).unwrap();
        let mut wrapped = b"DPAPI".to_vec();
        wrapped.extend(dpapi::protect(&key).unwrap());
        let local_state = serde_json::json!({
            "os_crypt": { "encrypted_key": base64::engine::general_purpose::STANDARD.encode(wrapped) }
        });
        fs::write(legacy.join(ELECTRON_LOCAL_STATE), local_state.to_string()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn legacy_migration_does_not_resurrect_after_clear() {
        let data = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        write_electron_fixture(legacy.path());

        let vault = Vault::new(data.path());
        let migrated = vault.migrate_from_electron(legacy.path()).unwrap();
        assert_eq!(migrated.cookie(), Some("SAPISID=abc; SID=1"));
        assert!(vault.exists());
        vault.clear().unwrap();
        assert!(!vault.exists());
        assert!(vault.migrate_from_electron(legacy.path()).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn legacy_import_shreds_only_its_own_folder() {
        // Release: o app Electron e o novo dividem a pasta; o cofre antigo some.
        let shared = tempfile::tempdir().unwrap();
        write_electron_fixture(shared.path());
        let vault = Vault::new(shared.path());
        assert!(vault.migrate_from_electron(shared.path()).is_some());
        assert!(!shared.path().join(ELECTRON_VAULT_FILE).exists());
        assert!(!shared.path().join(ELECTRON_LOCAL_STATE).exists());

        // Debug/E2E: pasta legada de outro app (o instalado) fica intacta.
        let data = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        write_electron_fixture(external.path());
        let before = fs::read(external.path().join(ELECTRON_VAULT_FILE)).unwrap();
        assert!(Vault::new(data.path())
            .migrate_from_electron(external.path())
            .is_some());
        assert_eq!(
            fs::read(external.path().join(ELECTRON_VAULT_FILE)).unwrap(),
            before
        );
        assert!(external.path().join(ELECTRON_LOCAL_STATE).exists());

        let shared_pin = tempfile::tempdir().unwrap();
        write_electron_fixture(shared_pin.path());
        Vault::new(shared_pin.path())
            .migrate_from_electron_with_key(shared_pin.path(), &[5u8; 32])
            .unwrap()
            .unwrap();
        assert!(!shared_pin.path().join(ELECTRON_VAULT_FILE).exists());
    }

    #[cfg(windows)]
    #[test]
    fn legacy_migration_with_pin_imports_after_unlock() {
        let data = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        write_electron_fixture(legacy.path());
        let vault = Vault::new(data.path());
        let key = [3u8; 32];
        let session = vault
            .migrate_from_electron_with_key(legacy.path(), &key)
            .unwrap()
            .unwrap();
        assert_eq!(session.cookie(), Some("SAPISID=abc; SID=1"));
        // Pasta legada externa (debug/E2E): só lida, nunca apagada.
        assert!(legacy.path().join(ELECTRON_VAULT_FILE).exists());
        assert!(legacy.path().join(ELECTRON_LOCAL_STATE).exists());
        assert_eq!(vault.kind().unwrap(), VaultKind::PinProtected);
        assert_eq!(
            vault.load_with_key(&key).unwrap().unwrap().cookie(),
            Some("SAPISID=abc; SID=1")
        );
        vault.mark_migration_done();
        assert!(vault
            .migrate_from_electron_with_key(legacy.path(), &key)
            .unwrap()
            .is_none());
    }

    #[cfg(windows)]
    #[test]
    fn corrupt_vault_is_unreadable_not_empty() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(VAULT_FILE), b"YMV1lixo").unwrap();
        assert!(matches!(
            Vault::new(dir.path()).load(),
            Err(VaultError::Unreadable)
        ));
    }
}
