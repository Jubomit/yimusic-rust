use std::fs;
use std::path::Path;

use serde_json::{Map, Value};
use yimusic_types::store_keys;

/// Marcador de migração concluída. Impede que o cofre/PIN/preferências do app
/// Electron sejam reimportados depois de logout ou purga.
pub const DONE_FILE: &str = "migration.done";

pub fn done(dir: &Path) -> bool {
    dir.join(DONE_FILE).is_file()
}

/// Só importa do app Electron quando ainda não existe nenhum artefato do app novo.
/// Isso evita ressuscitar a sessão de quem já usou o 2.x e deslogou antes do marcador existir.
pub fn should_migrate(dir: &Path) -> bool {
    !done(dir)
        && !dir.join(crate::vault::VAULT_FILE).exists()
        && !dir.join(crate::security::SECURITY_FILE).exists()
        && !dir.join(crate::storage::STATE_FILE).exists()
        && !dir.join(crate::storage::SESSION_FILE).exists()
}
pub fn mark_done(dir: &Path) {
    if let Err(e) = crate::util::write_atomic(&dir.join(DONE_FILE), b"1\n") {
        tracing::warn!("não foi possível gravar o marcador de migração: {e}");
    }
}

/// Apaga as credenciais do app Electron que possam sobreviver a logout/purga.
pub fn shred_legacy_credentials(dir: &Path) -> bool {
    let mut ok = true;
    for name in [
        crate::vault::ELECTRON_VAULT_FILE,
        crate::security::ELECTRON_SECURITY_FILE,
        crate::vault::ELECTRON_LOCAL_STATE,
    ] {
        if let Err(e) = crate::vault::shred_file(&dir.join(name)) {
            ok = false;
            tracing::warn!("falha ao apagar credencial legada {name}: {e}");
        }
    }
    ok
}

/// Purga completa: remove também o LevelDB do `localStorage` do app Electron.
pub fn remove_legacy_storage(dir: &Path) -> bool {
    let mut ok = true;
    let storage = dir.join("Local Storage");
    if let Err(e) = fs::remove_dir_all(&storage) {
        if e.kind() != std::io::ErrorKind::NotFound {
            ok = false;
            tracing::warn!("falha ao apagar local storage legado: {e}");
        }
    }
    if let Err(e) = crate::vault::shred_file(&dir.join(crate::vault::ELECTRON_LOCAL_STATE)) {
        ok = false;
        tracing::warn!("falha ao apagar Local State legado: {e}");
    }
    ok
}

pub const KEY_MAP: [(&str, &str); 14] = [
    ("ytm_player_prefs", store_keys::PREFS),
    ("ytm_player_session", store_keys::SESSION),
    ("ytm_user_account", store_keys::ACCOUNT),
    ("ytm_liked_tracks", store_keys::LIKED),
    ("ytm_private_playlists", store_keys::PRIVATE_PLAYLISTS),
    ("ytm_saved_playlists", store_keys::SAVED_PLAYLISTS),
    ("ytm_desktop_prefs", store_keys::DESKTOP_PREFS),
    ("ytm_lyrics_offsets", store_keys::LYRICS_OFFSETS),
    ("ytm_search_history", store_keys::SEARCH_HISTORY),
    ("ytm_play_history", store_keys::HISTORY),
    ("ytm_auto_download", store_keys::AUTO_DOWNLOAD),
    ("ytm_downloads_quota", store_keys::DOWNLOADS_QUOTA_GB),
    ("ytm_theme", store_keys::THEME),
    ("ytm_dev_error_sound", store_keys::DEV_ERROR_SOUND),
];

pub fn decode_entry(key: &[u8], value: &[u8]) -> Option<(String, String)> {
    let rest = key.strip_prefix(b"_")?;
    let sep = rest.iter().position(|b| *b == 0)?;
    let name = rest.get(sep + 1..)?.strip_prefix(&[1u8])?;
    let name: String = name.iter().map(|b| *b as char).collect();
    let text = match value.split_first()? {
        (1, latin) => latin.iter().map(|b| *b as char).collect(),
        (0, utf16) if utf16.len() % 2 == 0 => {
            let units: Vec<u16> = utf16
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            String::from_utf16(&units).ok()?
        }
        _ => return None,
    };
    Some((name, text))
}

pub fn map_values(raw: &[(String, String)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (from, to) in KEY_MAP {
        let Some((_, text)) = raw.iter().rev().find(|(k, _)| k == from) else {
            continue;
        };
        let value =
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone()));
        let value = match (to, value) {
            (store_keys::DOWNLOADS_QUOTA_GB, Value::Number(n)) => n
                .as_f64()
                .map_or(Value::Null, |f| Value::from(f.max(0.0).floor() as u64)),
            (_, v) => v,
        };
        if crate::storage::validate(to, &value).is_ok() {
            out.insert(to.to_owned(), value);
        }
    }
    out
}

pub fn read_local_storage(legacy_dir: &Path) -> Map<String, Value> {
    let src = legacy_dir.join("Local Storage").join("leveldb");
    if !src.is_dir() {
        return Map::new();
    }
    let tmp = std::env::temp_dir().join(format!("yimusic-ls-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    if fs::create_dir_all(&tmp).is_err() {
        return Map::new();
    }
    if let Ok(rd) = fs::read_dir(&src) {
        for e in rd.flatten() {
            let name = e.file_name();
            if name != "LOCK" {
                let _ = fs::copy(e.path(), tmp.join(&name));
            }
        }
    }
    let mut raw = Vec::new();
    let opts = rusty_leveldb::Options {
        create_if_missing: false,
        ..rusty_leveldb::Options::default()
    };
    if let Ok(mut db) = rusty_leveldb::DB::open(&tmp, opts) {
        if let Ok(mut it) = db.new_iter() {
            use rusty_leveldb::LdbIterator;
            while let Some((k, v)) = it.next() {
                if let Some(entry) = decode_entry(&k, &v) {
                    raw.push(entry);
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp);
    map_values(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(origin: &str, name: &str) -> Vec<u8> {
        let mut k = vec![b'_'];
        k.extend_from_slice(origin.as_bytes());
        k.push(0);
        k.push(1);
        k.extend_from_slice(name.as_bytes());
        k
    }

    #[test]
    fn decodes_latin1_and_utf16() {
        let mut latin = vec![1u8];
        latin.extend_from_slice(b"dark");
        assert_eq!(
            decode_entry(&key("file://", "ytm_theme"), &latin),
            Some(("ytm_theme".into(), "dark".into()))
        );
        let mut utf16 = vec![0u8];
        for u in "[\"Ação\"]".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(
            decode_entry(&key("file://", "ytm_search_history"), &utf16)
                .unwrap()
                .1,
            "[\"Ação\"]"
        );
        assert!(decode_entry(b"META:file://", b"x").is_none());
    }

    #[test]
    fn maps_known_keys_and_validates() {
        let raw = vec![
            ("ytm_theme".to_owned(), "oled".to_owned()),
            (
                "ytm_liked_tracks".to_owned(),
                "[\"BSTsnWoslP4\"]".to_owned(),
            ),
            ("ytm_player_prefs".to_owned(), "{\"volume\":0.5}".to_owned()),
            ("ytm_downloads_quota".to_owned(), "20".to_owned()),
            ("ytm_auto_download".to_owned(), "true".to_owned()),
            (
                "ytm_play_history".to_owned(),
                "{\"não\":\"lista\"}".to_owned(),
            ),
            ("outra_chave".to_owned(), "1".to_owned()),
        ];
        let m = map_values(&raw);
        assert_eq!(m["theme"], "oled");
        assert_eq!(m["liked"][0], "BSTsnWoslP4");
        assert_eq!(m["prefs"]["volume"], 0.5);
        assert_eq!(m["downloads_quota_gb"], 20);
        assert_eq!(m["auto_download"], true);
        assert!(!m.contains_key("history"), "tipo errado fica de fora");
        assert_eq!(m.len(), 5);
    }

    #[test]
    fn migration_marker_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!done(dir.path()));
        mark_done(dir.path());
        assert!(done(dir.path()));
    }

    #[test]
    fn existing_app_data_blocks_legacy_import() {
        let dir = tempfile::tempdir().unwrap();
        assert!(should_migrate(dir.path()));
        fs::write(dir.path().join(crate::vault::VAULT_FILE), b"x").unwrap();
        assert!(!should_migrate(dir.path()));
        let dir2 = tempfile::tempdir().unwrap();
        fs::write(dir2.path().join(crate::storage::STATE_FILE), b"{}").unwrap();
        assert!(!should_migrate(dir2.path()));
    }
}
