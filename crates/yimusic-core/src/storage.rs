use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};
use thiserror::Error;
use yimusic_types::{store_keys, DEFAULT_THEME, THEMES};

use crate::util::write_atomic;

pub const STATE_FILE: &str = "state.json";
pub const MAX_VALUE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Error, PartialEq)]
pub enum StoreError {
    #[error("chave desconhecida")]
    UnknownKey,
    #[error("valor inválido")]
    InvalidValue,
    #[error("valor grande demais")]
    TooLarge,
}

pub struct Store {
    path: PathBuf,
    inner: Mutex<Inner>,
}

struct Inner {
    data: Map<String, Value>,
    dirty: bool,
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(STATE_FILE);
        let data = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(Value::Object(map)) => sanitize_loaded(map),
                _ => {
                    tracing::warn!("state.json ilegível; preservado como .corrupt");
                    let _ = fs::rename(&path, dir.join(format!("{STATE_FILE}.corrupt")));
                    Map::new()
                }
            },
            Err(_) => Map::new(),
        };
        Self {
            path,
            inner: Mutex::new(Inner { data, dirty: false }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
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
        if inner.data.get(key) != Some(&value) {
            inner.data.insert(key.to_owned(), value);
            inner.dirty = true;
        }
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<(), StoreError> {
        if !store_keys::ALL.contains(&key) {
            return Err(StoreError::UnknownKey);
        }
        let mut inner = self.lock();
        if inner.data.remove(key).is_some() {
            inner.dirty = true;
        }
        Ok(())
    }

    pub fn remove_all_except(&self, keep: &[&str]) {
        let mut inner = self.lock();
        let before = inner.data.len();
        inner.data.retain(|k, _| keep.contains(&k.as_str()));
        if inner.data.len() != before {
            inner.dirty = true;
        }
    }

    pub fn wipe(&self) -> bool {
        let mut inner = self.lock();
        inner.data.clear();
        inner.dirty = false;
        let corrupt = self.path.with_extension("json.corrupt");
        crate::vault::shred_file(&self.path).is_ok() & crate::vault::shred_file(&corrupt).is_ok()
    }

    pub fn is_dirty(&self) -> bool {
        self.lock().dirty
    }

    pub fn flush(&self) -> std::io::Result<()> {
        let snapshot = {
            let mut inner = self.lock();
            if !inner.dirty {
                return Ok(());
            }
            inner.dirty = false;
            Value::Object(inner.data.clone())
        };
        let bytes = serde_json::to_vec_pretty(&snapshot).map_err(std::io::Error::other)?;
        let result = write_atomic(&self.path, &bytes);
        if result.is_err() {
            self.lock().dirty = true;
        }
        result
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
        | store_keys::SAVED_PLAYLISTS => value.is_array(),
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
}
