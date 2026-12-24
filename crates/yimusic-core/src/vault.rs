use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use yimusic_types::Account;
use zeroize::Zeroizing;

use crate::util::write_atomic;

pub const VAULT_FILE: &str = "vault.rs.enc";
pub const PAUSED_FILE: &str = "vault.paused.enc";
pub const ELECTRON_VAULT_FILE: &str = "vault.enc";
pub const ELECTRON_LOCAL_STATE: &str = "Local State";
const MAGIC_V1: &[u8; 4] = b"YMV1";
const MAGIC_PAUSED: &[u8; 4] = b"YMP1";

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
    #[error("sessão inválida")]
    InvalidSession,
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultKind {
    Missing,
    Legacy,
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
pub trait Protector: Send + Sync {
    fn protect(&self, data: &[u8]) -> Option<Vec<u8>>;
    fn unprotect(&self, data: &[u8]) -> Option<Vec<u8>>;
}

#[cfg(not(windows))]
static PROTECTOR: std::sync::OnceLock<Box<dyn Protector>> = std::sync::OnceLock::new();

#[cfg(not(windows))]
pub fn set_protector(protector: Box<dyn Protector>) {
    let _ = PROTECTOR.set(protector);
}

#[cfg(not(windows))]
pub(crate) mod dpapi {
    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        super::PROTECTOR.get()?.protect(data)
    }
    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        super::PROTECTOR.get()?.unprotect(data)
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
    } else {
        Err(VaultError::Unreadable)
    }
}

fn decrypt_v1(blob: &[u8]) -> Result<Option<Session>, VaultError> {
    let plain = Zeroizing::new(dpapi::unprotect(blob).ok_or(VaultError::Unreadable)?);
    let text = std::str::from_utf8(&plain).map_err(|_| VaultError::Unreadable)?;
    Session::parse(text).map(Some).ok_or(VaultError::Unreadable)
}

fn dpapi_with_magic(magic: &[u8; 4], plain: &[u8]) -> Result<Vec<u8>, VaultError> {
    let blob = dpapi::protect(plain).ok_or(VaultError::Crypto)?;
    let mut out = Vec::with_capacity(magic.len() + blob.len());
    out.extend_from_slice(magic);
    out.extend_from_slice(&blob);
    Ok(out)
}

#[derive(Serialize)]
struct PausedRef<'a> {
    cookie: &'a str,
    account: &'a Account,
}

#[derive(Deserialize)]
struct PausedData {
    cookie: String,
    account: Account,
}

pub struct PausedSession {
    pub session: Session,
    pub account: Account,
}

fn clear_sealed(path: &Path) -> Result<(), VaultError> {
    let mut first_err = None;
    match crate::util::temp_siblings(path) {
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
    if let Err(e) = shred_file(path) {
        first_err.get_or_insert(e);
    }
    match first_err {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}

pub struct Vault {
    path: PathBuf,
    paused: PathBuf,
}

impl Vault {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(VAULT_FILE),
            paused: data_dir.join(PAUSED_FILE),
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

    pub fn load(&self) -> Result<Option<Session>, VaultError> {
        let Some(bytes) = read_raw(&self.path)? else {
            return Ok(None);
        };
        match kind_of(&bytes)? {
            VaultKind::Legacy => decrypt_v1(&bytes[MAGIC_V1.len()..]),
            VaultKind::Missing => Ok(None),
        }
    }

    pub fn save(&self, session: &Session) -> Result<(), VaultError> {
        let text = session.serialize();
        if Session::parse(text).is_none() {
            return Err(VaultError::InvalidSession);
        }
        let out = dpapi_with_magic(MAGIC_V1, text.as_bytes())?;
        write_atomic(&self.path, &out)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), VaultError> {
        if let Some(dir) = self.path.parent() {
            crate::migration::mark_done(dir);
            let _ = shred_file(&dir.join(ELECTRON_VAULT_FILE));
        }
        clear_sealed(&self.path)
    }

    pub fn has_paused(&self) -> bool {
        self.paused.exists()
    }

    pub fn pause(&self, session: &Session, account: &Account) -> Result<(), VaultError> {
        let plain = Zeroizing::new(
            serde_json::to_vec(&PausedRef {
                cookie: session.serialize(),
                account,
            })
            .map_err(|_| VaultError::InvalidSession)?,
        );
        write_atomic(&self.paused, &dpapi_with_magic(MAGIC_PAUSED, &plain)?)?;
        if let Err(e) = self.clear() {
            if self.exists() {
                if self.save(session).is_ok() {
                    let _ = self.clear_paused();
                }
                return Err(e);
            }
            tracing::warn!("cofre: sobra da sessão ativa não apagada: {e}");
        }
        Ok(())
    }

    pub fn load_paused(&self) -> Result<Option<PausedSession>, VaultError> {
        let Some(bytes) = read_raw(&self.paused)? else {
            return Ok(None);
        };
        let blob = bytes
            .strip_prefix(MAGIC_PAUSED)
            .ok_or(VaultError::Unreadable)?;
        let plain = Zeroizing::new(dpapi::unprotect(blob).ok_or(VaultError::Unreadable)?);
        let data: PausedData =
            serde_json::from_slice(&plain).map_err(|_| VaultError::Unreadable)?;
        let session = Session::parse(&Zeroizing::new(data.cookie)).ok_or(VaultError::Unreadable)?;
        Ok(Some(PausedSession {
            session,
            account: data.account,
        }))
    }

    pub fn clear_paused(&self) -> Result<(), VaultError> {
        clear_sealed(&self.paused)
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
    fn paused_session_is_sealed_and_restored() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        let session = cookie("SAPISID=abc; SID=1");
        let account = Account {
            name: "Pessoa".into(),
            email: "pessoa@example.com".into(),
            ..Account::default()
        };
        v.save(&session).unwrap();
        v.pause(&session, &account).unwrap();
        assert!(!v.exists() && v.has_paused());
        let raw = fs::read(dir.path().join(PAUSED_FILE)).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("SAPISID") && !text.contains("Pessoa"));
        let paused = v.load_paused().unwrap().unwrap();
        assert_eq!(paused.session.cookie(), Some("SAPISID=abc; SID=1"));
        assert_eq!(paused.account, account);
        v.clear_paused().unwrap();
        assert!(v.load_paused().unwrap().is_none());
        fs::write(dir.path().join(PAUSED_FILE), b"YMP1lixo").unwrap();
        assert!(matches!(v.load_paused(), Err(VaultError::Unreadable)));
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_pause_never_loses_both_copies() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::new(dir.path());
        let session = cookie("SAPISID=abc; SID=1");
        v.save(&session).unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(dir.path().join(VAULT_FILE))
            .unwrap();
        assert!(v.pause(&session, &Account::default()).is_err());
        drop(held);
        let active = v.load().ok().flatten();
        let paused = v.load_paused().ok().flatten().map(|p| p.session);
        assert!(active.or(paused) == Some(session));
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
    fn old_pin_vault_is_unreadable_and_login_overwrites_it() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(VAULT_FILE), b"YMV2antigo").unwrap();
        let v = Vault::new(dir.path());
        assert!(matches!(v.load(), Err(VaultError::Unreadable)));
        v.save(&cookie("SAPISID=abc; SID=1")).unwrap();
        assert_eq!(v.kind().unwrap(), VaultKind::Legacy);
    }

    #[cfg(windows)]
    #[test]
    fn legacy_import_shreds_only_its_own_folder() {
        let shared = tempfile::tempdir().unwrap();
        write_electron_fixture(shared.path());
        let vault = Vault::new(shared.path());
        assert!(vault.migrate_from_electron(shared.path()).is_some());
        assert!(!shared.path().join(ELECTRON_VAULT_FILE).exists());
        assert!(!shared.path().join(ELECTRON_LOCAL_STATE).exists());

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
