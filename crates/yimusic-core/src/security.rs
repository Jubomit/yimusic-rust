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
    let mut path = String::with_capacity(decoded.len());
    for c in decoded.chars() {
        if !(c == '/' && path.ends_with('/')) {
            path.push(c);
        }
    }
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
pub const PIN_MIN: usize = 6;
pub const PIN_MAX: usize = 32;
const PIN_MIN_LEGACY: usize = 4;
const MAX_FREE_ATTEMPTS: u32 = 5;
const MAX_BACKOFF_MS: f64 = 5.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinHash {
    pub salt: String,
    pub hash: String,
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

fn hash_pin(pin: &str, salt: &[u8]) -> Option<Vec<u8>> {
    let params = scrypt::Params::new(14, 8, 1, 32).ok()?;
    let mut out = vec![0u8; 32];
    scrypt::scrypt(pin.as_bytes(), salt, &params, &mut out).ok()?;
    Some(out)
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
        lock.locked =
            lock.unreadable || (lock.settings.pin.is_some() && lock.settings.auto_lock_minutes > 0);
        lock
    }

    fn load(&mut self) {
        self.settings = LockSettings::default();
        self.unreadable = false;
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
        hash_pin(pin, &salt).is_some_and(|got| same(&got, &expected))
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
        LockResult {
            success: true,
            ..LockResult::default()
        }
    }

    pub fn lock_if_enabled(&mut self) -> bool {
        if !self.locked && self.settings.pin.is_some() && self.settings.auto_lock_minutes > 0 {
            self.locked = true;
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
        if self.settings.pin.is_none() {
            self.locked = false;
        }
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
        let mut salt = [0u8; 16];
        if getrandom::getrandom(&mut salt).is_err() {
            return LockResult::err("Não foi possível gerar o PIN.");
        }
        let Some(hash) = hash_pin(pin, &salt) else {
            return LockResult::err("Não foi possível gerar o PIN.");
        };
        self.commit(|s| {
            s.pin = Some(PinHash {
                salt: hex_encode(&salt),
                hash: hex_encode(&hash),
            })
        })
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
        let out = self.commit(|s| {
            s.pin = None;
            s.auto_lock_minutes = 0;
        });
        if out.success {
            self.locked = false;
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
        self.settings = LockSettings::default();
        self.unreadable = false;
        self.locked = false;
        let mut ok = true;
        let dir = self
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        crate::migration::mark_done(&dir);
        if let Err(e) = shred_file(&dir.join(ELECTRON_SECURITY_FILE)) {
            tracing::warn!("segurança: falha ao apagar credencial legada: {e}");
        }
        let names: Vec<PathBuf> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                n == SECURITY_FILE
                    || (n.starts_with(&format!("{SECURITY_FILE}.")) && n.ends_with(".tmp"))
            })
            .collect();
        for p in names {
            ok &= shred_file(&p).is_ok();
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
        assert!(!l.set_pin("12345", "", 0.0).success, "curto demais");
        assert!(l.set_pin("123456", "", 0.0).success);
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
        assert!(l.unlock("123456", 0.0).success && !l.is_locked());
        l.lock();
        for i in 1..=4 {
            let r = l.unlock("000000", 0.0);
            assert!(
                !r.success && r.retry_after_ms.is_none(),
                "erro {i} sem espera"
            );
        }
        let r = l.unlock("000000", 10.0);
        assert_eq!(r.retry_after_ms, Some(1000.0), "5º erro começa a espera");
        let r = l.unlock("123456", 500.0);
        assert!(
            !r.success && r.retry_after_ms == Some(510.0),
            "PIN certo durante a espera não entra"
        );
        let r = l.unlock("000000", 2000.0);
        assert_eq!(r.retry_after_ms, Some(2000.0), "6º erro dobra");
        let mut l = Lock::open(dir.path(), None);
        assert!(
            !l.unlock("123456", 3000.0).success,
            "ainda bloqueado pela espera"
        );
        assert!(l.unlock("123456", 5000.0).success);
        assert!(l.remove_pin("123456", 5000.0).success);
        assert_eq!(l.state().auto_lock_minutes, 0);
        assert!(l.wipe());
        assert!(!dir.path().join(SECURITY_FILE).exists());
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
