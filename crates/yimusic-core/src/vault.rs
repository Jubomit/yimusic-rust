use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde_json::Value;
use thiserror::Error;

use crate::util::write_atomic;

pub const VAULT_FILE: &str = "vault.rs.enc";
pub const ELECTRON_VAULT_FILE: &str = "vault.enc";
pub const ELECTRON_LOCAL_STATE: &str = "Local State";
const MAGIC: &[u8; 4] = b"YMV1";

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

#[derive(Clone, PartialEq)]
pub enum Session {
    Cookie(String),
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
        looks_authenticated(text).then(|| Session::Cookie(text.to_owned()))
    }

    fn serialize(&self) -> String {
        match self {
            Session::Cookie(c) => c.clone(),
        }
    }

    pub fn cookie(&self) -> Option<&str> {
        match self {
            Session::Cookie(c) => Some(c),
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

pub(crate) fn read_electron_encrypted(dir: &Path, file: &str) -> Option<String> {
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

fn decrypt_v10(key: &[u8], blob: &[u8]) -> Option<String> {
    let rest = blob.strip_prefix(b"v10")?;
    if key.len() != 32 || rest.len() < 12 + 16 {
        return None;
    }
    let (nonce, ct) = rest.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let plain = cipher.decrypt(Nonce::from_slice(nonce), ct).ok()?;
    String::from_utf8(plain).ok()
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

    pub fn load(&self) -> Result<Option<Session>, VaultError> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let blob = bytes.strip_prefix(MAGIC).ok_or(VaultError::Unreadable)?;
        let plain = dpapi::unprotect(blob).ok_or(VaultError::Unreadable)?;
        let text = String::from_utf8(plain).map_err(|_| VaultError::Unreadable)?;
        Session::parse(&text)
            .map(Some)
            .ok_or(VaultError::Unreadable)
    }

    pub fn save(&self, session: &Session) -> Result<(), VaultError> {
        if Session::parse(&session.serialize()).is_none() {
            return Err(VaultError::InvalidSession);
        }
        let blob = dpapi::protect(session.serialize().as_bytes()).ok_or(VaultError::Crypto)?;
        let mut out = Vec::with_capacity(MAGIC.len() + blob.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&blob);
        write_atomic(&self.path, &out)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), VaultError> {
        if let Some(dir) = self.path.parent() {
            crate::migration::mark_done(dir);
            // O cofre legado (app Electron) pode estar na mesma pasta no release.
            let _ = shred_file(&dir.join(ELECTRON_VAULT_FILE));
        }
        shred_file(&self.path)?;
        Ok(())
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
                tracing::info!("sessão do app Electron importada para o cofre");
                Some(session)
            }
            Err(e) => {
                tracing::warn!("falha ao gravar sessão importada: {e}");
                None
            }
        }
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
            for fill in [0xFFu8, 0x00] {
                let _ = f.seek(SeekFrom::Start(0));
                let _ = f
                    .write_all(&vec![fill; size as usize])
                    .and_then(|_| f.sync_all());
            }
        }
    }
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookie_and_rejects_oauth() {
        assert!(Session::parse("SAPISID=abc; SID=x").is_some());
        assert!(Session::parse("PREF=1; VISITOR=2").is_none());
        assert!(Session::parse("SAPISID=").is_none());
        assert!(Session::parse(r#"{"type":"oauth","tokens":{"access_token":"t"}}"#).is_none());
    }

    #[test]
    fn debug_never_leaks_session() {
        let s = Session::Cookie("SAPISID=segredo".into());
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
        assert_eq!(decrypt_v10(&key, &blob).as_deref(), Some("SAPISID=a"));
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
        assert!(v.save(&Session::Cookie("PREF=1".into())).is_err());
        v.save(&Session::Cookie("SAPISID=abc; SID=1".into()))
            .unwrap();
        let raw = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!String::from_utf8_lossy(&raw).contains("SAPISID"));
        assert_eq!(
            v.load().unwrap(),
            Some(Session::Cookie("SAPISID=abc; SID=1".into()))
        );
        v.clear().unwrap();
        assert!(!v.exists());
        v.clear().unwrap();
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
    #[test]
    fn legacy_migration_does_not_resurrect_after_clear() {
        let data = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        let key = [7u8; 32];
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [3u8; 12];
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), b"SAPISID=abc; SID=1".as_ref())
            .unwrap();
        let mut blob = b"v10".to_vec();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        fs::write(legacy.path().join(ELECTRON_VAULT_FILE), blob).unwrap();
        let mut wrapped = b"DPAPI".to_vec();
        wrapped.extend(dpapi::protect(&key).unwrap());
        let local_state = serde_json::json!({
            "os_crypt": { "encrypted_key": base64::engine::general_purpose::STANDARD.encode(wrapped) }
        });
        fs::write(
            legacy.path().join(ELECTRON_LOCAL_STATE),
            local_state.to_string(),
        )
        .unwrap();

        let vault = Vault::new(data.path());
        assert_eq!(
            vault.migrate_from_electron(legacy.path()),
            Some(Session::Cookie("SAPISID=abc; SID=1".into()))
        );
        assert!(vault.exists());
        vault.clear().unwrap();
        assert!(!vault.exists());
        assert!(vault.migrate_from_electron(legacy.path()).is_none());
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
