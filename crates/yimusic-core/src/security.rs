use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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

/// Preferências de privacidade. O arquivo pode trazer campos da antiga trava por
/// PIN; eles são ignorados e somem na próxima gravação.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub lyrics_external: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lyrics_external: true,
        }
    }
}

pub struct PrefsStore {
    path: PathBuf,
    prefs: Prefs,
}

impl PrefsStore {
    pub fn open(data_dir: &Path, legacy_dir: Option<&Path>) -> Self {
        let mut store = Self {
            path: data_dir.join(SECURITY_FILE),
            prefs: Prefs::default(),
        };
        match fs::read(&store.path) {
            Ok(bytes) => {
                let parsed = bytes
                    .strip_prefix(MAGIC)
                    .and_then(dpapi::unprotect)
                    .and_then(|p| serde_json::from_slice::<Prefs>(&p).ok());
                match parsed {
                    Some(p) => store.prefs = p,
                    None => store.unknown(),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !crate::migration::done(data_dir) {
                    store.import_electron(legacy_dir);
                }
            }
            Err(_) => store.unknown(),
        }
        store
    }

    /// Sem saber a escolha do usuário, nada é enviado a terceiros.
    fn unknown(&mut self) {
        self.prefs.lyrics_external = false;
        tracing::warn!("segurança: preferências ilegíveis; letras externas desligadas");
    }

    fn import_electron(&mut self, legacy_dir: Option<&Path>) {
        let Some(text) =
            legacy_dir.and_then(|d| read_electron_encrypted(d, ELECTRON_SECURITY_FILE))
        else {
            return;
        };
        if let Ok(p) = serde_json::from_str::<Prefs>(&text) {
            self.prefs = p;
            if let Err(e) = self.save() {
                tracing::warn!("segurança: importação do app Electron não gravada: {e}");
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        let json = serde_json::to_vec(&self.prefs).map_err(|e| e.to_string())?;
        let blob = dpapi::protect(&json)
            .ok_or("A proteção de credenciais do Windows (DPAPI) não está disponível.")?;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&blob);
        write_atomic(&self.path, &out).map_err(|e| e.to_string())
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs
    }

    pub fn lyrics_external(&self) -> bool {
        self.prefs.lyrics_external
    }

    pub fn set_lyrics_external(&mut self, enabled: bool) -> Result<Prefs, String> {
        let before = self.prefs;
        self.prefs.lyrics_external = enabled;
        if let Err(e) = self.save() {
            self.prefs = before;
            return Err(e);
        }
        Ok(self.prefs)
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
            self.prefs = Prefs::default();
            crate::migration::mark_done(&dir);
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
    fn old_pin_settings_keep_only_privacy_prefs() {
        let p: Prefs = serde_json::from_str(
            r#"{"autoLockMinutes":5,"pin":{"salt":"aa","hash":"bb"},"lyricsExternal":false}"#,
        )
        .unwrap();
        assert!(!p.lyrics_external);
    }

    #[cfg(windows)]
    #[test]
    fn prefs_persist_and_wipe() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = PrefsStore::open(dir.path(), None);
        assert!(s.lyrics_external());
        s.set_lyrics_external(false).unwrap();
        assert!(!PrefsStore::open(dir.path(), None).lyrics_external());
        assert!(s.wipe());
        assert!(!dir.path().join(SECURITY_FILE).exists());
        assert!(s.lyrics_external());
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_prefs_disable_external_lyrics() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(SECURITY_FILE), b"YMS1lixo").unwrap();
        assert!(!PrefsStore::open(dir.path(), None).lyrics_external());
    }
}
