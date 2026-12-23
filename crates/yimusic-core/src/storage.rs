use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};
use thiserror::Error;
use yimusic_types::{store_keys, DEFAULT_THEME, THEMES};

use crate::util::write_atomic;

pub const STATE_FILE: &str = "state.json";
pub const SESSION_FILE: &str = "session.json";
pub const MAX_VALUE_BYTES: usize = 2 * 1024 * 1024;
const FILE_MAGIC: &[u8; 4] = b"YMS3";

#[derive(Debug, Error, PartialEq)]
pub enum StoreError {
    #[error("chave desconhecida")]
    UnknownKey,
    #[error("valor invÃ¡lido")]
    InvalidValue,
    #[error("valor grande demais")]
    TooLarge,
    #[error("estado nÃ£o carregado; gravaÃ§Ã£o bloqueada")]
    ReadOnly,
}

pub struct Store {
    path: PathBuf,
    session_path: PathBuf,
    inner: Mutex<Inner>,
    /// Serializa snapshot + gravaÃ§Ã£o contra wipe/logout. Sem isto, um `flush`
    /// em voo pode regravar o estado que a purga acabou de apagar.
    write: Mutex<()>,
}

struct Inner {
    data: Map<String, Value>,
    dirty: bool,
    session_dirty: bool,
    read_only: bool,
}

/// Debug/test builds gravam JSON puro para os E2E e ferramentas de diagnÃ³stico;
/// o release cifra. A leitura entende os dois formatos em qualquer build.
fn encode_file(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    if cfg!(debug_assertions) {
        Ok(bytes.to_vec())
    } else {
        seal_file(bytes)
    }
}

fn seal_file(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    #[cfg(windows)]
    {
        let blob = crate::vault::dpapi::protect(bytes)
            .ok_or_else(|| std::io::Error::other("DPAPI indisponÃvel para o estado"))?;
        let mut out = Vec::with_capacity(FILE_MAGIC.len() + blob.len());
        out.extend_from_slice(FILE_MAGIC);
        out.extend_from_slice(&blob);
        Ok(out)
    }
    #[cfg(not(windows))]
    {
        Ok(bytes.to_vec())
    }
}

/// `Some((mapa, veio_cifrado))`; `None` Ã© arquivo ilegÃvel. JSON puro Ã©
/// aceito para migrar instalaÃ§Ãµes antigas; o prÃ³ximo flush cifra.
fn decode_file(bytes: &[u8]) -> Option<(Map<String, Value>, bool)> {
    #[cfg(windows)]
    {
        if let Some(rest) = bytes.strip_prefix(FILE_MAGIC) {
            let plain = crate::vault::dpapi::unprotect(rest)?;
            let map = serde_json::from_slice::<Value>(&plain)
                .ok()?
                .as_object()?
                .clone();
            return Some((sanitize_loaded(map), true));
        }
    }
    let map = serde_json::from_slice::<Value>(bytes)
        .ok()?
        .as_object()?
        .clone();
    Some((sanitize_loaded(map), false))
}

fn quarantine(dir: &Path, path: &Path, label: &str) {
    tracing::warn!("{label} ilegÃvel; preservado como .corrupt");
    let corrupt = dir.join(format!("{label}.corrupt"));
    let _ = fs::remove_file(&corrupt);
    if let Err(e) = fs::rename(path, &corrupt) {
        tracing::warn!("{label} nÃ£o pÃ´de ser preservado: {e}");
    }
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(STATE_FILE);
        let session_path = dir.join(SESSION_FILE);
        let (mut data, read_only, mut dirty) = match fs::read(&path) {
            Ok(bytes) => match decode_file(&bytes) {
                Some((map, encrypted)) => (map, false, !encrypted),
                None => {
                    quarantine(dir, &path, STATE_FILE);
                    if path.exists() {
                        (Map::new(), true, false)
                    } else {
                        (Map::new(), false, false)
                    }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Map::new(), false, false),
            Err(e) => {
                tracing::warn!("state.json nÃ£o pÃ´de ser lido; gravando em somente leitura: {e}");
                (Map::new(), true, false)
            }
        };

        let state_had_session = data.contains_key(store_keys::SESSION);
        let mut session_dirty = false;
        match fs::read(&session_path) {
            Ok(bytes) => match decode_file(&bytes) {
                Some((mut map, encrypted)) => {
                    if let Some(value) = map.remove(store_keys::SESSION) {
                        data.insert(store_keys::SESSION.to_owned(), value);
                    }
                    session_dirty = !encrypted;
                }
                None => quarantine(dir, &session_path, SESSION_FILE),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("session.json nÃ£o pÃ´de ser lido: {e}"),
        }
        if state_had_session {
            // A chave saiu do state.json; reescreve o arquivo sem ela.
            dirty = true;
        }
        if data.contains_key(store_keys::SESSION) && !session_dirty {
            session_dirty = true;
        }
        Self {
            path,
            session_path,
            inner: Mutex::new(Inner {
                data,
                dirty,
                session_dirty,
                read_only,
            }),
            write: Mutex::new(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_write(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_read_only(&self) -> bool {
        self.lock().read_only
    }

    pub fn get_all(&self) -> Value {
        Value::Object(self.lock().data.clone())
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.lock().data.get(key).cloned()
    }

    pub fn set(&self, key: &str, value: Value) -> Result<(), StoreError> {
        validate(key, &value)?;
        let mut inner = self.lock();
        if inner.read_only {
            return Err(StoreError::ReadOnly);
        }
        if inner.data.get(key) != Some(&value) {
            inner.data.insert(key.to_owned(), value);
            if key == store_keys::SESSION {
                inner.session_dirty = true;
            } else {
                inner.dirty = true;
            }
        }
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<(), StoreError> {
        if !store_keys::ALL.contains(&key) {
            return Err(StoreError::UnknownKey);
        }
        let mut inner = self.lock();
        if inner.read_only {
            return Err(StoreError::ReadOnly);
        }
        if inner.data.remove(key).is_some() {
            if key == store_keys::SESSION {
                inner.session_dirty = true;
            } else {
                inner.dirty = true;
            }
        }
        Ok(())
    }

    pub fn remove_all_except(&self, keep: &[&str]) {
        let _write = self.lock_write();
        let mut inner = self.lock();
        if inner.read_only {
            return;
        }
        let before = inner.data.len();
        let had_session = inner.data.contains_key(store_keys::SESSION);
        inner.data.retain(|k, _| keep.contains(&k.as_str()));
        if had_session && !inner.data.contains_key(store_keys::SESSION) {
            inner.session_dirty = true;
        }
        if inner.data.len() != before {
            inner.dirty = true;
        }
    }

    pub fn wipe(&self) -> bool {
        let _write = self.lock_write();
        let mut inner = self.lock();
        if inner.read_only {
            return false;
        }
        let mut removed = true;
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        match fs::read_dir(parent) {
            Ok(entries) => {
                for entry in entries {
                    let Ok(entry) = entry else {
                        removed = false;
                        continue;
                    };
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if !name.starts_with(STATE_FILE) && !name.starts_with(SESSION_FILE) {
                        continue;
                    }
                    if crate::vault::shred_file(&entry.path()).is_err() {
                        removed = false;
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!("wipe: estado nÃ£o pÃ´de ser listado: {e}");
                removed = false;
            }
        }
        // Purga (SEC-14): a memÃ³ria sai sempre, mesmo que algum arquivo nÃ£o
        // tenha sido apagado, para o app desbloqueado nÃ£o ver os dados antigos.
        // Se sobrou arquivo, `dirty` faz o prÃ³ximo flush sobrescrevÃª-lo vazio.
        inner.data.clear();
        inner.dirty = !removed;
        inner.session_dirty = !removed;
        if removed {
            // Purga completa: nenhuma escrita atrasada da UI pode recriar o
            // estado antes do prÃ³ximo boot.
            inner.read_only = true;
        }
        removed
    }

    pub fn is_dirty(&self) -> bool {
        let inner = self.lock();
        inner.dirty || inner.session_dirty
    }

    pub fn flush(&self) -> std::io::Result<()> {
        let _write = self.lock_write();
        let (state, session, state_dirty, session_dirty) = {
            let mut inner = self.lock();
            if inner.read_only {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "estado nÃ£o carregado; gravaÃ§Ã£o bloqueada",
                ));
            }
            if !inner.dirty && !inner.session_dirty {
                return Ok(());
            }
            let mut state = inner.data.clone();
            let session = state.remove(store_keys::SESSION);
            let state_dirty = inner.dirty;
            let session_dirty = inner.session_dirty;
            inner.dirty = false;
            inner.session_dirty = false;
            (state, session, state_dirty, session_dirty)
        };

        if state_dirty {
            let result = (|| -> std::io::Result<()> {
                let value = Value::Object(state);
                let bytes = serde_json::to_vec(&value).map_err(std::io::Error::other)?;
                let sealed = encode_file(&bytes)?;
                write_atomic(&self.path, &sealed)
            })();
            if let Err(e) = result {
                let mut inner = self.lock();
                inner.dirty = true;
                inner.session_dirty = true;
                return Err(e);
            }
        }
        if session_dirty {
            let result = (|| -> std::io::Result<()> {
                match session {
                    Some(value) => {
                        let wrapped = Value::Object(Map::from_iter([(
                            store_keys::SESSION.to_owned(),
                            value,
                        )]));
                        let bytes = serde_json::to_vec(&wrapped).map_err(std::io::Error::other)?;
                        let sealed = encode_file(&bytes)?;
                        write_atomic(&self.session_path, &sealed)
                    }
                    None => match fs::remove_file(&self.session_path) {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(e) => Err(e),
                    },
                }
            })();
            if let Err(e) = result {
                self.lock().session_dirty = true;
                return Err(e);
            }
        }
        Ok(())
    }
}

pub fn validate(key: &str, value: &Value) -> Result<(), StoreError> {
    if !store_keys::ALL.contains(&key) {
        return Err(StoreError::UnknownKey);
    }
    if serde_json::to_vec(value)
        .map(|v| v.len())
        .unwrap_or(usize::MAX)
        > MAX_VALUE_BYTES
    {
        return Err(StoreError::TooLarge);
    }
    let ok = match key {
        store_keys::THEME => value.as_str().is_some_and(|t| THEMES.contains(&t)),
        store_keys::AUTO_DOWNLOAD | store_keys::DEV_ERROR_SOUND => value.is_boolean(),
        store_keys::DOWNLOADS_QUOTA_GB => value.as_u64().is_some_and(|n| n <= 1024),
        store_keys::LIKED
        | store_keys::HISTORY
        | store_keys::SEARCH_HISTORY
        | store_keys::PRIVATE_PLAYLISTS
        | store_keys::SAVED_PLAYLISTS
        | store_keys::YOUTUBE_LINKS
        | store_keys::LOCAL_PLAYLISTS => value.is_array(),
        _ => value.is_object(),
    };
    if ok {
        Ok(())
    } else {
        Err(StoreError::InvalidValue)
    }
}

fn sanitize_loaded(map: Map<String, Value>) -> Map<String, Value> {
    map.into_iter()
        .filter(|(k, v)| validate(k, v).is_ok())
        .collect()
}

pub fn theme_of(store: &Store) -> String {
    store
        .get(store_keys::THEME)
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| DEFAULT_THEME.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_unknown_keys_and_bad_values() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path());
        assert_eq!(
            s.set("ytm_theme", json!("dark")),
            Err(StoreError::UnknownKey)
        );
        assert_eq!(s.set("theme", json!("neon")), Err(StoreError::InvalidValue));
        assert_eq!(s.set("theme", json!(1)), Err(StoreError::InvalidValue));
        assert_eq!(
            s.set("downloads_quota_gb", json!(5000)),
            Err(StoreError::InvalidValue)
        );
        assert_eq!(s.set("liked", json!({})), Err(StoreError::InvalidValue));
        let huge = json!("x".repeat(MAX_VALUE_BYTES));
        assert_eq!(
            s.set("prefs", json!({ "a": huge })),
            Err(StoreError::TooLarge)
        );
        assert!(!s.is_dirty());
    }

    #[test]
    fn persists_and_reloads() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path());
        assert_eq!(theme_of(&s), "auto");
        s.set("theme", json!("oled")).unwrap();
        s.set("liked", json!(["abc"])).unwrap();
        assert!(s.is_dirty());
        s.flush().unwrap();
        assert!(!s.is_dirty());
        let s2 = Store::open(dir.path());
        assert_eq!(theme_of(&s2), "oled");
        assert_eq!(s2.get("liked"), Some(json!(["abc"])));
    }

    #[test]
    fn same_value_does_not_dirty() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path());
        s.set("theme", json!("dark")).unwrap();
        s.flush().unwrap();
        s.set("theme", json!("dark")).unwrap();
        assert!(!s.is_dirty());
    }

    #[test]
    fn corrupt_file_is_preserved_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), b"{nao e json").unwrap();
        let s = Store::open(dir.path());
        assert_eq!(s.get_all(), json!({}));
        assert!(dir.path().join("state.json.corrupt").exists());
    }

    #[test]
    fn drops_invalid_entries_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(STATE_FILE),
            br#"{"theme":"neon","liked":["a"],"evil":1}"#,
        )
        .unwrap();
        let s = Store::open(dir.path());
        assert_eq!(s.get_all(), json!({ "liked": ["a"] }));
    }

    #[test]
    fn remove_all_except_keeps_listed() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path());
        s.set("theme", json!("light")).unwrap();
        s.set("liked", json!(["a"])).unwrap();
        s.remove_all_except(&["theme"]);
        assert_eq!(s.get_all(), json!({ "theme": "light" }));
    }

    #[test]
    fn read_error_opens_read_only_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(STATE_FILE)).unwrap();
        let s = Store::open(dir.path());
        assert!(s.is_read_only());
        assert_eq!(s.set("theme", json!("dark")), Err(StoreError::ReadOnly));
        assert_eq!(s.remove("theme"), Err(StoreError::ReadOnly));
        assert_eq!(
            s.flush().unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert!(dir.path().join(STATE_FILE).is_dir());
        assert!(!s.wipe());
        assert!(dir.path().join(STATE_FILE).is_dir());
    }

    #[test]
    fn missing_state_file_is_writable() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path());
        assert!(!s.is_read_only());
        s.set("theme", json!("dark")).unwrap();
        assert!(s.flush().is_ok());
    }

    #[test]
    fn wipe_removes_state_temporaries_and_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), br#"{"theme":"dark"}"#).unwrap();
        fs::write(dir.path().join("state.json.corrupt"), b"lixo").unwrap();
        fs::write(
            dir.path().join("state.json.123.abc.7.tmp"),
            b"snapshot completo",
        )
        .unwrap();
        fs::write(dir.path().join("unrelated.json"), b"keep").unwrap();
        let s = Store::open(dir.path());
        s.set("theme", json!("light")).unwrap();
        assert!(s.is_dirty());
        assert!(s.wipe());
        assert!(!s.is_dirty());
        assert!(!dir.path().join(STATE_FILE).exists());
        assert!(!dir.path().join("state.json.corrupt").exists());
        assert!(!dir.path().join("state.json.123.abc.7.tmp").exists());
        assert!(dir.path().join("unrelated.json").exists());
    }

    #[test]
    fn wipe_failure_clears_memory_and_stays_dirty() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), br#"{"theme":"dark"}"#).unwrap();
        fs::create_dir(dir.path().join("state.json.blocked")).unwrap();
        let s = Store::open(dir.path());
        s.set("theme", json!("light")).unwrap();
        assert!(!s.wipe());
        // Purga parcial: nada antigo fica visÃvel em memÃ³ria depois do
        // desbloqueio, e o flush seguinte regrava o arquivo vazio.
        assert!(s.is_dirty());
        assert_eq!(s.get("theme"), None);
        assert!(dir.path().join("state.json.blocked").is_dir());
    }

    #[test]
    fn session_is_split_from_state() {
        let dir = tempfile::tempdir().unwrap();
        let session = json!({ "queue": [], "index": 0, "time": 12 });
        let s = Store::open(dir.path());
        s.set("theme", json!("dark")).unwrap();
        s.set("session", session.clone()).unwrap();
        s.flush().unwrap();
        assert!(dir.path().join(SESSION_FILE).exists());
        let reloaded = Store::open(dir.path());
        assert_eq!(reloaded.get("theme"), Some(json!("dark")));
        assert_eq!(reloaded.get("session"), Some(session));
    }

    #[test]
    fn legacy_session_moves_to_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(STATE_FILE),
            br#"{"theme":"dark","session":{"queue":[],"time":1}}"#,
        )
        .unwrap();
        let s = Store::open(dir.path());
        assert_eq!(s.get("session"), Some(json!({ "queue": [], "time": 1 })));
        s.flush().unwrap();
        assert!(dir.path().join(SESSION_FILE).exists());
        let s2 = Store::open(dir.path());
        assert_eq!(s2.get("session"), Some(json!({ "queue": [], "time": 1 })));
    }

    #[cfg(windows)]
    #[test]
    fn state_file_seal_roundtrips() {
        let raw = br#"{"theme":"dark","liked":["dQw4w9WgXcQ"]}"#;
        let sealed = seal_file(raw).unwrap();
        assert!(sealed.starts_with(FILE_MAGIC));
        assert!(serde_json::from_slice::<Value>(&sealed).is_err());
        let (map, encrypted) = decode_file(&sealed).unwrap();
        assert!(encrypted);
        assert_eq!(map["theme"], json!("dark"));
    }
}
