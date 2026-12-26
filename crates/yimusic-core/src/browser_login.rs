#[cfg(windows)]
use std::fs::File;
use std::io;
#[cfg(windows)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{json, Value};
use yimusic_types::{is_cookie_name, is_cookie_value, parse_cookie_string};
use zeroize::{Zeroize, Zeroizing};

const PROFILE_PREFIX: &str = "yimusic-browser-profile-";
const LOGIN_FOLDER: &str = "login-browser";
const PENDING: &str = "pending";
const KEPT: &str = "session";
const RENEW_TIMEOUT: Duration = Duration::from_secs(25);
const CDP_START_TIMEOUT: Duration = Duration::from_secs(15);
const STALE_PROFILE_AGE: Duration = Duration::from_secs(60 * 60);
pub const LOGIN_URL: &str =
    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const CHROMIUM_EXE_NAMES: [&str; 11] = [
    "chrome.exe",
    "msedge.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "chromium.exe",
    "arc.exe",
    "browser.exe",
    "whale.exe",
    "thorium.exe",
    "yandex.exe",
];
const LOGIN_ORIGINS: [&str; 3] = [
    "https://music.youtube.com",
    "https://www.youtube.com",
    "https://accounts.google.com",
];
const SESSION_STATE_JS: &str = "location.hostname === 'music.youtube.com' && document.readyState === 'complete' ? 'in' : location.hostname === 'accounts.google.com' && location.pathname.includes('/signin/') ? 'asked' : ''";
const STRONG_COOKIE_NAMES: [&str; 2] = ["SAPISID", "__Secure-3PAPISID"];

#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub name: String,
    pub executable: PathBuf,
    pub is_chromium: bool,
}

#[derive(Debug, PartialEq)]
pub enum LoginError {
    Cancelled,
    Failed {
        reason: &'static str,
        message: String,
    },
}

fn fail(reason: &'static str, message: impl Into<String>) -> LoginError {
    LoginError::Failed {
        reason,
        message: message.into(),
    }
}

fn file_name_lower(p: &Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn browser_name_for(executable: &Path) -> String {
    let base = file_name_lower(executable);
    let full = executable.to_string_lossy().to_ascii_lowercase();
    match base.as_str() {
        "chrome.exe" if full.contains("chromium") => "Chromium".into(),
        "chrome.exe" => "Google Chrome".into(),
        "msedge.exe" => "Microsoft Edge".into(),
        "opera.exe" if full.contains("opera gx") => "Opera GX".into(),
        "opera.exe" => "Opera".into(),
        "brave.exe" => "Brave".into(),
        "vivaldi.exe" => "Vivaldi".into(),
        "arc.exe" => "Arc".into(),
        "browser.exe" | "yandex.exe" => "Yandex".into(),
        "whale.exe" => "Naver Whale".into(),
        "thorium.exe" => "Thorium".into(),
        "firefox.exe" => "Firefox".into(),
        b => b
            .strip_suffix(".exe")
            .filter(|s| !s.is_empty())
            .unwrap_or("Navegador")
            .to_owned(),
    }
}

pub fn is_chromium_executable(executable: &Path) -> bool {
    CHROMIUM_EXE_NAMES.contains(&file_name_lower(executable).as_str())
}

pub fn parse_browser_command(command: &str) -> String {
    let t = command.trim();
    if t.is_empty() {
        return String::new();
    }
    if let Some(rest) = t.strip_prefix('"') {
        return rest
            .find('"')
            .map(|end| rest[..end].to_owned())
            .unwrap_or_default();
    }
    let lower = t.to_ascii_lowercase();
    if let Some(i) = lower.find(".exe") {
        let end = i + 4;
        if t[end..].is_empty() || t[end..].starts_with(char::is_whitespace) {
            return t[..end].trim().to_owned();
        }
    }
    t.split_whitespace().next().unwrap_or("").to_owned()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CdpCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires: f64,
}

fn is_usable(c: &CdpCookie, now_s: f64) -> bool {
    let domain = c.domain.to_ascii_lowercase();
    let domain = domain.trim_start_matches('.');
    if domain != "youtube.com" && !domain.ends_with(".youtube.com") {
        return false;
    }
    if !(c.path == "/" || c.path.is_empty()) {
        return false;
    }
    !(c.expires > 0.0 && c.expires <= now_s)
}

pub fn build_cookie_string(cookies: &[CdpCookie], now_s: f64) -> Zeroizing<String> {
    let mut usable: Vec<&CdpCookie> = cookies
        .iter()
        .filter(|c| is_usable(c, now_s))
        .filter(|c| is_cookie_name(&c.name) && is_cookie_value(&c.value))
        .collect();
    usable.sort_by_key(|c| std::cmp::Reverse(c.domain.len()));
    let mut seen = std::collections::HashSet::new();
    let mut line = Zeroizing::new(String::new());
    for c in usable {
        if !seen.insert(c.name.as_str()) {
            continue;
        }
        if !line.is_empty() {
            line.push_str("; ");
        }
        line.push_str(&c.name);
        line.push('=');
        line.push_str(&c.value);
    }
    let mut parsed = parse_cookie_string(&line);
    let mut out = Zeroizing::new(String::new());
    for (name, value) in &parsed {
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(name);
        out.push('=');
        out.push_str(value);
    }
    for (name, value) in &mut parsed {
        name.zeroize();
        value.zeroize();
    }
    out
}

pub fn has_strong_cookies(cookies: &[CdpCookie], now_s: f64) -> bool {
    cookies
        .iter()
        .any(|c| is_usable(c, now_s) && STRONG_COOKIE_NAMES.contains(&c.name.as_str()))
}

fn env_path(var: &str, parts: &[&str]) -> Option<PathBuf> {
    let base = std::env::var_os(var)?;
    let mut p = PathBuf::from(base);
    for part in parts {
        p.push(part);
    }
    Some(p)
}

fn known_browsers() -> Vec<(&'static str, Vec<Option<PathBuf>>)> {
    vec![
        (
            "Google Chrome",
            vec![
                env_path(
                    "PROGRAMFILES",
                    &["Google", "Chrome", "Application", "chrome.exe"],
                ),
                env_path(
                    "PROGRAMFILES(X86)",
                    &["Google", "Chrome", "Application", "chrome.exe"],
                ),
                env_path(
                    "LOCALAPPDATA",
                    &["Google", "Chrome", "Application", "chrome.exe"],
                ),
            ],
        ),
        (
            "Microsoft Edge",
            vec![
                env_path(
                    "PROGRAMFILES(X86)",
                    &["Microsoft", "Edge", "Application", "msedge.exe"],
                ),
                env_path(
                    "PROGRAMFILES",
                    &["Microsoft", "Edge", "Application", "msedge.exe"],
                ),
            ],
        ),
        (
            "Opera GX",
            vec![
                env_path("LOCALAPPDATA", &["Programs", "Opera GX", "opera.exe"]),
                env_path("PROGRAMFILES", &["Opera GX", "opera.exe"]),
                env_path("PROGRAMFILES(X86)", &["Opera GX", "opera.exe"]),
            ],
        ),
        (
            "Opera",
            vec![
                env_path("LOCALAPPDATA", &["Programs", "Opera", "opera.exe"]),
                env_path("PROGRAMFILES", &["Opera", "opera.exe"]),
                env_path("PROGRAMFILES(X86)", &["Opera", "opera.exe"]),
            ],
        ),
        (
            "Brave",
            vec![
                env_path(
                    "PROGRAMFILES",
                    &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                ),
                env_path(
                    "PROGRAMFILES(X86)",
                    &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                ),
                env_path(
                    "LOCALAPPDATA",
                    &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                ),
            ],
        ),
        (
            "Vivaldi",
            vec![
                env_path("LOCALAPPDATA", &["Vivaldi", "Application", "vivaldi.exe"]),
                env_path("PROGRAMFILES", &["Vivaldi", "Application", "vivaldi.exe"]),
            ],
        ),
        (
            "Chromium",
            vec![
                env_path("PROGRAMFILES", &["Chromium", "Application", "chrome.exe"]),
                env_path("LOCALAPPDATA", &["Chromium", "Application", "chrome.exe"]),
            ],
        ),
    ]
}

pub fn detect_installed_browsers() -> Vec<Browser> {
    known_browsers()
        .into_iter()
        .filter_map(|(name, paths)| {
            paths
                .into_iter()
                .flatten()
                .find(|p| p.exists())
                .map(|executable| Browser {
                    name: name.into(),
                    executable,
                    is_chromium: true,
                })
        })
        .collect()
}

#[cfg(windows)]
pub fn default_browser() -> Option<Browser> {
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_SZ,
    };
    fn read(
        root: windows_sys::Win32::System::Registry::HKEY,
        key: &str,
        value: Option<&str>,
    ) -> Option<String> {
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (k, v) = (wide(key), value.map(wide));
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: buffers UTF-16 válidos; `size` em bytes do buffer de saída
        let rc = unsafe {
            RegGetValueW(
                root,
                k.as_ptr(),
                v.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc != 0 {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
    }
    let prog_id = read(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        Some("ProgId"),
    )?;
    let prog_id = prog_id.trim();
    if prog_id.is_empty() {
        return None;
    }
    let command = read(
        HKEY_CLASSES_ROOT,
        &format!(r"{prog_id}\shell\open\command"),
        None,
    )?;
    let executable = PathBuf::from(parse_browser_command(&command));
    if !executable.exists() {
        return None;
    }
    Some(Browser {
        name: browser_name_for(&executable),
        is_chromium: is_chromium_executable(&executable),
        executable,
    })
}

#[cfg(not(windows))]
pub fn default_browser() -> Option<Browser> {
    None
}

pub fn find_chromium_browser() -> Option<Browser> {
    default_browser()
        .filter(|b| b.is_chromium)
        .or_else(|| detect_installed_browsers().into_iter().next())
}

fn remove_profile_dirs(base: &Path, max_age: Option<Duration>) -> bool {
    let now = SystemTime::now();
    let mut ok = true;
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(PROFILE_PREFIX)
        {
            continue;
        }
        let old = match max_age {
            None => true,
            Some(max_age) => entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > max_age),
        };
        if !old {
            continue;
        }
        let path = entry.path();
        if let Err(e) = std::fs::remove_dir_all(&path) {
            if path.exists() {
                tracing::warn!("login: perfil temporário não removido: {e}");
                ok = false;
            }
        }
    }
    ok
}

pub fn cleanup_abandoned_profiles() -> bool {
    remove_profile_dirs(&std::env::temp_dir(), None)
}

pub fn cleanup_stale_profiles() -> bool {
    remove_profile_dirs(&std::env::temp_dir(), Some(STALE_PROFILE_AGE))
}

pub fn purge_profiles() -> bool {
    let old = remove_profile_dirs(&std::env::temp_dir(), None);
    finish_interrupted_login() && old
}

pub fn finish_interrupted_login() -> bool {
    wipe_profiles(&login_root(), &[PENDING, KEPT])
}

pub fn discard_interrupted_login() -> bool {
    wipe_profiles(&login_root(), &[PENDING])
}

pub fn has_interrupted_login() -> bool {
    !markers(&login_root(), PENDING).is_empty()
}

pub fn has_kept_session() -> bool {
    !markers(&login_root(), KEPT).is_empty()
}

fn markers(root: &Path, kind: &str) -> Vec<PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == kind))
        .collect()
}

pub fn renew_session() -> Option<Zeroizing<String>> {
    renew_in(&login_root(), LOGIN_URL)
}

fn renew_in(root: &Path, url: &str) -> Option<Zeroizing<String>> {
    let _guard = LOGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let marker = markers(root, PENDING)
        .into_iter()
        .chain(markers(root, KEPT))
        .next()?;
    let executable = PathBuf::from(std::fs::read_to_string(&marker).ok()?.trim());
    let profile = LoginProfile::at(marker.with_extension(""));
    if !is_chromium_executable(&executable) || !profile.path.exists() {
        return None;
    }
    if profile.in_use() {
        tracing::warn!("login: a janela de login ainda está aberta");
        return None;
    }
    let (mut child, mut cdp) = launch_pipe(&executable, &profile.path).ok()?;
    let cookie = cdp.renewed_session(url, RENEW_TIMEOUT);
    close_browser(&mut child, cdp);
    if cookie.is_none() {
        tracing::warn!("login: o navegador de login também está sem a conta");
    } else if !profile.keep(&executable) {
        tracing::warn!("login: sessão do navegador não marcada para renovação");
    }
    cookie
}

static LOGIN_LOCK: Mutex<()> = Mutex::new(());

fn login_root() -> PathBuf {
    crate::paths::local_dir().join(LOGIN_FOLDER)
}

struct LoginProfile {
    path: PathBuf,
    marker: PathBuf,
    kept: PathBuf,
}

impl LoginProfile {
    fn new(root: &Path, browser: &Browser) -> Self {
        let slug: String = browser
            .name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        Self::at(root.join(slug))
    }

    fn at(path: PathBuf) -> Self {
        Self {
            marker: path.with_extension(PENDING),
            kept: path.with_extension(KEPT),
            path,
        }
    }

    #[cfg(windows)]
    fn in_use(&self) -> bool {
        const SHARING_VIOLATION: i32 = 32;
        std::fs::OpenOptions::new()
            .write(true)
            .open(self.path.join("lockfile"))
            .is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
    }

    #[cfg(not(windows))]
    fn in_use(&self) -> bool {
        false
    }

    fn keep(&self, executable: &Path) -> bool {
        std::fs::write(&self.kept, executable.to_string_lossy().as_bytes()).is_ok()
            && (std::fs::remove_file(&self.marker).is_ok() || !self.marker.exists())
    }

    fn begin(&self, executable: &Path) -> Result<(), LoginError> {
        if (self.marker.exists() || self.kept.exists()) && !self.finish(executable) {
            return Err(fail(
                "cleanup-failed",
                "O login anterior não foi encerrado. Feche a janela de login do navegador e tente de novo.",
            ));
        }
        let created = !self.path.exists();
        std::fs::create_dir_all(&self.path).map_err(|e| fail("launch-failed", e.to_string()))?;
        if created && !restrict_profile_acl(&self.path) {
            let _ = std::fs::remove_dir_all(&self.path);
            return Err(fail(
                "acl-failed",
                "Não foi possível restringir o acesso ao perfil de login do navegador (icacls indisponível ou bloqueado por política).",
            ));
        }
        std::fs::write(&self.marker, executable.to_string_lossy().as_bytes())
            .map_err(|e| fail("launch-failed", e.to_string()))
    }

    fn finish(&self, executable: &Path) -> bool {
        !self.in_use() && (!self.path.exists() || wipe(executable, &self.path)) && self.done()
    }

    fn done(&self) -> bool {
        for marker in [&self.marker, &self.kept] {
            if std::fs::remove_file(marker).is_err() && marker.exists() {
                return false;
            }
        }
        let _ = std::fs::remove_dir_all(&self.path);
        true
    }
}

fn wipe(executable: &Path, profile: &Path) -> bool {
    let Ok((mut child, mut cdp)) = launch_pipe(executable, profile) else {
        return false;
    };
    let forgotten = cdp.forget_session();
    if forgotten {
        let _ = cdp.clear_cache(true);
    }
    close_browser(&mut child, cdp) && forgotten
}

fn wipe_profiles(root: &Path, kinds: &[&str]) -> bool {
    let _guard = LOGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ok = true;
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return true,
        Err(e) => {
            tracing::warn!("login: perfis pendentes não listados: {e}");
            return false;
        }
    };
    for entry in entries {
        let marker = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                tracing::warn!("login: perfil pendente ilegível: {e}");
                ok = false;
                continue;
            }
        };
        let known = kinds
            .iter()
            .any(|kind| marker.extension().is_some_and(|e| e == *kind));
        if !known || !marker.exists() {
            continue;
        }
        let executable = std::fs::read_to_string(&marker).unwrap_or_default();
        let executable = Path::new(executable.trim());
        let profile = LoginProfile::at(marker.with_extension(""));
        if !(is_chromium_executable(executable) && profile.finish(executable)) {
            tracing::warn!("login: a sessão de um login interrompido não foi apagada");
            ok = false;
        }
    }
    ok
}

#[cfg(windows)]
fn restrict_profile_acl(path: &Path) -> bool {
    let Some(user) = std::env::var("USERNAME").ok().filter(|u| !u.is_empty()) else {
        return false;
    };
    let Some(icacls) = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .map(|root| root.join("System32").join("icacls.exe"))
        .filter(|p| p.is_file())
    else {
        tracing::warn!("login: icacls.exe não encontrado; ambiente gerenciado?");
        return false;
    };
    let principal = match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user.clone(),
    };
    let grant = |who: &str| {
        let status = Command::new(&icacls)
            .arg(path)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{who}:(OI)(CI)F"))
            .args(["/T", "/Q"])
            .status();
        matches!(status, Ok(s) if s.success())
    };
    grant(&principal) || (principal != user && grant(&user))
}

#[cfg(not(windows))]
fn restrict_profile_acl(_: &Path) -> bool {
    true
}

fn launch_args(profile: &Path, url: &str) -> Vec<String> {
    vec![
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-sync".into(),
        "--disable-extensions".into(),
        "--disable-component-update".into(),
        "--disable-session-crashed-bubble".into(),
        "--allow-browser-signin=false".into(),
        "--disable-save-password-bubble".into(),
        "--disable-features=OptimizationGuideModelDownloading,OptimizationHints,OptimizationHintsFetching,OptimizationTargetPrediction".into(),
        url.into(),
    ]
}

fn pipe_debug_args(input_handle: u32, output_handle: u32) -> Vec<String> {
    vec![
        "--headless=new".into(),
        "--remote-debugging-pipe".into(),
        format!("--remote-debugging-io-pipes={input_handle},{output_handle}"),
        "--disable-background-networking".into(),
    ]
}

fn launch(executable: &Path, profile: &Path, url: &str) -> io::Result<Child> {
    let mut cmd = Command::new(executable);
    cmd.args(launch_args(profile, url))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
}

#[cfg(windows)]
fn launch_pipe(executable: &Path, profile: &Path) -> io::Result<(Child, CdpPipe)> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Pipes::CreatePipe;

    fn pair() -> io::Result<(OwnedHandle, OwnedHandle)> {
        let mut read: HANDLE = std::ptr::null_mut();
        let mut write: HANDLE = std::ptr::null_mut();
        // SAFETY: ponteiros válidos; atributos nulos deixam os handles não herdáveis
        let ok = unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), 0) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: handles recém-criados e válidos
        Ok(unsafe {
            (
                OwnedHandle::from_raw_handle(read),
                OwnedHandle::from_raw_handle(write),
            )
        })
    }

    let (parent_read, child_write) = pair()?;
    let (child_read, parent_write) = pair()?;
    // SAFETY: handles válidos; marca só os extremos usados pelo Chromium como herdáveis
    unsafe {
        if SetHandleInformation(
            child_read.as_raw_handle() as HANDLE,
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        ) == 0
            || SetHandleInformation(
                child_write.as_raw_handle() as HANDLE,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    let input = child_read.as_raw_handle() as usize as u32;
    let output = child_write.as_raw_handle() as usize as u32;
    let mut cmd = Command::new(executable);
    cmd.args(launch_args(profile, "about:blank"))
        .args(pipe_debug_args(input, output))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = cmd.spawn()?;
    drop(child_read);
    drop(child_write);
    let reader = File::from(parent_read);
    let writer = File::from(parent_write);
    Ok((
        child,
        CdpPipe {
            reader,
            writer,
            pending: Zeroizing::new(Vec::new()),
            next: 1,
        },
    ))
}

#[cfg(not(windows))]
fn launch_pipe(_: &Path, _: &Path) -> io::Result<(Child, CdpPipe)> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "depuração por pipe indisponível nesta plataforma",
    ))
}

fn kill_tree(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let mut cmd = Command::new("taskkill");
    cmd.args(["/PID", &child.id().to_string(), "/T", "/F"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.output();
    let _ = child.kill();
}

fn wait_exit(child: &mut Child, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[cfg(windows)]
fn process_windows(pid: u32) -> Vec<(isize, String)> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };
    struct Ctx {
        pid: u32,
        out: Vec<(isize, String)>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> i32 {
        // SAFETY: `lp` aponta para o `Ctx` vivo durante o EnumWindows
        let ctx = unsafe { &mut *(lp as *mut Ctx) };
        let mut wpid = 0u32;
        // SAFETY: hwnd vem do próprio EnumWindows
        unsafe { GetWindowThreadProcessId(hwnd, &mut wpid) };
        if wpid == ctx.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut buf = [0u16; 512];
            // SAFETY: buffer de 512 posições
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            ctx.out.push((
                hwnd as isize,
                String::from_utf16_lossy(&buf[..n.max(0) as usize]),
            ));
        }
        1
    }
    let mut ctx = Ctx {
        pid,
        out: Vec::new(),
    };
    // SAFETY: callback e contexto válidos durante a chamada
    unsafe { EnumWindows(Some(cb), &mut ctx as *mut Ctx as LPARAM) };
    ctx.out
}

#[cfg(not(windows))]
fn process_windows(_: u32) -> Vec<(isize, String)> {
    Vec::new()
}

#[cfg(windows)]
fn close_windows(pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    for (h, _) in process_windows(pid) {
        // SAFETY: handle de janela obtido agora do EnumWindows
        unsafe { PostMessageW(h as _, WM_CLOSE, 0, 0) };
    }
}

#[cfg(not(windows))]
fn close_windows(_: u32) {}

#[derive(Debug, PartialEq)]
enum WatchOutcome {
    Login,
    Exit,
    Timeout,
    Cancelled,
}

fn watch_login_window(child: &mut Child, timeout: Duration, cancel: &AtomicBool) -> WatchOutcome {
    let end = Instant::now() + timeout;
    let mut seen = false;
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return WatchOutcome::Cancelled;
        }
        let windows = process_windows(child.id());
        if !windows.is_empty() {
            seen = true;
            if windows.iter().any(|(_, t)| t.contains("YouTube Music")) {
                return WatchOutcome::Login;
            }
        } else if seen || matches!(child.try_wait(), Ok(Some(_))) {
            return WatchOutcome::Exit;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    WatchOutcome::Timeout
}

fn take_message(pending: &mut Vec<u8>) -> Option<Value> {
    loop {
        let end = pending.iter().position(|b| *b == 0)?;
        let mut bytes: Vec<u8> = pending[..=end].to_vec();
        pending[..=end].zeroize();
        let rest = pending.len() - end - 1;
        pending.copy_within(end + 1.., 0);
        pending.truncate(rest);
        let parsed = serde_json::from_slice::<Value>(&bytes[..bytes.len() - 1]).ok();
        bytes.zeroize();
        if let Some(value) = parsed {
            return Some(value);
        }
    }
}

#[cfg(windows)]
const CDP_PENDING_MAX: usize = 8 * 1024 * 1024;

#[cfg(windows)]
struct CdpPipe {
    reader: File,
    writer: File,
    pending: Zeroizing<Vec<u8>>,
    next: u64,
}

#[cfg(windows)]
impl CdpPipe {
    fn next_message(&mut self, deadline: Instant) -> Option<Value> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;

        loop {
            if let Some(value) = take_message(&mut self.pending) {
                return Some(value);
            }
            if Instant::now() >= deadline {
                return None;
            }
            let mut available = 0u32;
            // SAFETY: handle e ponteiros válidos durante a chamada
            let ok = unsafe {
                PeekNamedPipe(
                    self.reader.as_raw_handle() as HANDLE,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return None;
            }
            if available == 0 {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            let mut buf = [0u8; 8192];
            let n = self.reader.read(&mut buf).ok()?;
            if n == 0 {
                return None;
            }
            if self.pending.len() + n > CDP_PENDING_MAX {
                tracing::warn!(
                    "login: resposta do CDP acima de {CDP_PENDING_MAX} bytes; descartada"
                );
                self.pending.zeroize();
                buf.zeroize();
                return None;
            }
            self.pending.extend_from_slice(&buf[..n]);
            buf.zeroize();
        }
    }

    fn send(&mut self, method: &str) -> Option<Value> {
        self.send_with(method, json!({}))
    }

    fn send_with(&mut self, method: &str, params: Value) -> Option<Value> {
        self.send_to(None, method, params)
    }

    fn send_to(&mut self, session: Option<&str>, method: &str, params: Value) -> Option<Value> {
        let id = self.next;
        self.next += 1;
        let mut request = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        let mut message = request.to_string().into_bytes();
        message.push(0);
        self.writer.write_all(&message).ok()?;
        self.writer.flush().ok()?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let mut value = self.next_message(deadline)?;
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                return value.get_mut("result").map(Value::take);
            }
        }
    }

    fn send_nowait(&mut self, method: &str) -> bool {
        let id = self.next;
        self.next += 1;
        let mut message = json!({ "id": id, "method": method })
            .to_string()
            .into_bytes();
        message.push(0);
        self.writer.write_all(&message).is_ok() && self.writer.flush().is_ok()
    }

    fn cookies(&mut self) -> Option<Vec<CdpCookie>> {
        let mut result = self
            .send("Network.getAllCookies")
            .or_else(|| self.send("Storage.getCookies"))?;
        let cookies = result.get_mut("cookies")?.take();
        serde_json::from_value(cookies).ok()
    }

    fn forget_session(&mut self) -> bool {
        self.send("Storage.clearCookies").is_some()
            && self.cookies().is_some_and(|left| left.is_empty())
    }

    fn attach(&mut self) -> Option<String> {
        let targets = self.send("Target.getTargets")?;
        let page = targets["targetInfos"]
            .as_array()?
            .iter()
            .find(|t| t["type"] == "page")?["targetId"]
            .as_str()?
            .to_owned();
        let attached = self.send_with(
            "Target.attachToTarget",
            json!({ "targetId": page, "flatten": true }),
        )?;
        Some(attached["sessionId"].as_str()?.to_owned())
    }

    fn whereabouts(&mut self) -> String {
        let place = self.attach().and_then(|session| {
            self.send_to(
                Some(&session),
                "Runtime.evaluate",
                json!({ "expression": "location.hostname + location.pathname", "returnByValue": true }),
            )
        });
        let place = place
            .as_ref()
            .and_then(|v| v["result"]["value"].as_str())
            .unwrap_or_default();
        let session = self
            .cookies()
            .is_some_and(|mut c| session_line(&mut c).is_some());
        format!("{place} (cookies de conta: {session})")
    }

    fn renewed_session(&mut self, url: &str, timeout: Duration) -> Option<Zeroizing<String>> {
        let end = Instant::now() + timeout;
        let session = loop {
            if let Some(session) = self.attach() {
                break session;
            }
            if Instant::now() >= end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        self.send_to(Some(&session), "Page.navigate", json!({ "url": url }))?;
        let mut asked = 0;
        while Instant::now() < end && asked < 8 {
            std::thread::sleep(Duration::from_millis(500));
            let state = self.send_to(
                Some(&session),
                "Runtime.evaluate",
                json!({ "expression": SESSION_STATE_JS, "returnByValue": true }),
            );
            match state.as_ref().and_then(|v| v["result"]["value"].as_str()) {
                Some("in") => {
                    std::thread::sleep(Duration::from_secs(2));
                    return session_line(&mut self.cookies()?);
                }
                Some("asked") => asked += 1,
                _ => asked = 0,
            }
        }
        tracing::warn!("login: renovação parou em {}", self.whereabouts());
        None
    }

    fn clear_cache(&mut self, storage: bool) -> Option<()> {
        let session = self.attach()?;
        self.send_to(Some(&session), "Network.clearBrowserCache", json!({}))?;
        if !storage {
            return Some(());
        }
        for origin in LOGIN_ORIGINS {
            self.send_to(
                Some(&session),
                "Storage.clearDataForOrigin",
                json!({ "origin": origin, "storageTypes": "all" }),
            )?;
        }
        Some(())
    }
}

#[cfg(windows)]
impl Drop for CdpPipe {
    fn drop(&mut self) {
        self.pending.zeroize();
    }
}

#[cfg(not(windows))]
struct CdpPipe;

#[cfg(not(windows))]
impl CdpPipe {
    fn send(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn send_nowait(&mut self, _: &str) -> bool {
        false
    }

    fn cookies(&mut self) -> Option<Vec<CdpCookie>> {
        None
    }

    fn forget_session(&mut self) -> bool {
        false
    }

    fn clear_cache(&mut self, _: bool) -> Option<()> {
        None
    }

    fn renewed_session(&mut self, _: &str, _: Duration) -> Option<Zeroizing<String>> {
        None
    }
}

fn now_s() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

pub fn capture_cookies(
    browser: &Browser,
    login_url: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: impl Fn(&str),
) -> Result<Zeroizing<String>, LoginError> {
    let _guard = LOGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let profile = LoginProfile::new(&login_root(), browser);
    profile.begin(&browser.executable)?;
    let result = run_capture(
        browser,
        &profile.path,
        login_url,
        timeout,
        cancel,
        &progress,
    );
    let stored = match &result {
        Ok(_) => profile.keep(&browser.executable),
        Err(_) => profile.finish(&browser.executable),
    };
    let cookie = result?;
    if !stored {
        profile.finish(&browser.executable);
        return Err(fail(
            "cleanup-failed",
            "Não foi possível guardar a sessão do navegador de login. Feche a janela dele e tente de novo.",
        ));
    }
    Ok(cookie)
}

fn run_capture(
    browser: &Browser,
    profile: &Path,
    login_url: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: &dyn Fn(&str),
) -> Result<Zeroizing<String>, LoginError> {
    let mut child = launch(&browser.executable, profile, login_url)
        .map_err(|e| fail("launch-failed", format!("Falha ao abrir o navegador: {e}")))?;
    let outcome = watch_login_window(&mut child, timeout, cancel);
    match outcome {
        WatchOutcome::Login => {}
        other => {
            kill_tree(&mut child);
            wait_exit(&mut child, Duration::from_secs(3));
            return Err(match other {
                WatchOutcome::Timeout => fail(
                    "timeout",
                    "O login demorou demais e foi cancelado. Tente de novo.",
                ),
                _ => LoginError::Cancelled,
            });
        }
    }
    progress("Login detectado! Capturando a sessão...");
    close_windows(child.id());
    if !wait_exit(&mut child, Duration::from_secs(3)) {
        kill_tree(&mut child);
        wait_exit(&mut child, Duration::from_secs(3));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(LoginError::Cancelled);
    }
    let (mut child, mut cdp) = launch_pipe(&browser.executable, profile)
        .map_err(|e| fail("launch-failed", format!("Falha ao abrir o navegador: {e}")))?;
    let out = read_cookies(&mut cdp, cancel);
    if cdp.clear_cache(false).is_none() {
        tracing::warn!("login: cache do navegador de login não foi limpo");
    }
    close_browser(&mut child, cdp);
    out
}

fn close_browser(child: &mut Child, mut cdp: CdpPipe) -> bool {
    // Sem esperar resposta: um `Browser.close` pode travar até 10 s.
    cdp.send_nowait("Browser.close");
    drop(cdp);
    if wait_exit(child, Duration::from_secs(8)) {
        return true;
    }
    kill_tree(child);
    wait_exit(child, Duration::from_secs(3));
    false
}

fn session_line(cookies: &mut [CdpCookie]) -> Option<Zeroizing<String>> {
    let now = now_s();
    let line = has_strong_cookies(cookies, now).then(|| build_cookie_string(cookies, now));
    for cookie in cookies {
        cookie.value.zeroize();
    }
    line.filter(|l| l.contains("SAPISID=") || l.contains("__Secure-3PAPISID="))
}

fn read_cookies(cdp: &mut CdpPipe, cancel: &AtomicBool) -> Result<Zeroizing<String>, LoginError> {
    let end = Instant::now() + CDP_START_TIMEOUT;
    let mut connected = false;
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return Err(LoginError::Cancelled);
        }
        if let Some(mut cookies) = cdp.cookies() {
            connected = true;
            if let Some(line) = session_line(&mut cookies) {
                return Ok(line);
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(if connected {
        fail(
            "no-cookies",
            "Não encontrei a sessão do YouTube no navegador. Faça login e tente de novo.",
        )
    } else {
        fail(
            "launch-failed",
            "O navegador não aceitou a depuração por pipe (--remote-debugging-io-pipes). Atualize o Chromium/Edge ou use \"Colar cookies\". Nenhuma porta TCP foi aberta.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_commands_and_names() {
        assert_eq!(
            parse_browser_command(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#
            ),
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        );
        assert_eq!(
            parse_browser_command(r"C:\Edge\msedge.exe --x %1"),
            r"C:\Edge\msedge.exe"
        );
        assert_eq!(parse_browser_command(r"C:\x\y.exe"), r"C:\x\y.exe");
        assert_eq!(parse_browser_command("   "), "");
        assert_eq!(
            browser_name_for(Path::new(r"C:\Opera GX\opera.exe")),
            "Opera GX"
        );
        assert_eq!(
            browser_name_for(Path::new(r"C:\Chromium\Application\chrome.exe")),
            "Chromium"
        );
        assert_eq!(browser_name_for(Path::new(r"C:\x\firefox.exe")), "Firefox");
        assert!(is_chromium_executable(Path::new(r"C:\x\msedge.exe")));
        assert!(!is_chromium_executable(Path::new(r"C:\x\firefox.exe")));
    }

    #[test]
    fn cookie_string_from_cdp() {
        let c = |n: &str, v: &str, d: &str, p: &str, e: f64| CdpCookie {
            name: n.into(),
            value: v.into(),
            domain: d.into(),
            path: p.into(),
            expires: e,
        };
        let cookies = vec![
            c("SID", "geral", ".youtube.com", "/", -1.0),
            c("SID", "especifico", "music.youtube.com", "/", -1.0),
            c("SAPISID", "s", ".youtube.com", "/", 9e9),
            c("VELHO", "x", ".youtube.com", "/", 10.0),
            c("G", "x", ".google.com", "/", -1.0),
            c("P", "x", ".youtube.com", "/watch", -1.0),
            c("RUIM", "a;b", ".youtube.com", "/", -1.0),
        ];
        assert_eq!(
            &*build_cookie_string(&cookies, 1000.0),
            "SID=especifico; SAPISID=s"
        );
        assert!(has_strong_cookies(&cookies, 1000.0));
        assert!(!has_strong_cookies(&cookies[..2], 1000.0));
    }

    #[test]
    fn pipe_args_never_expose_tcp() {
        let args = pipe_debug_args(123, 456);
        assert!(args.iter().any(|a| a == "--remote-debugging-pipe"));
        assert!(args
            .iter()
            .any(|a| a == "--remote-debugging-io-pipes=123,456"));
        assert!(
            !args.iter().any(|a| a.starts_with("--remote-debugging-port")
                || a.starts_with("--remote-debugging-address"))
        );
        let normal = launch_args(Path::new(r"C:\tmp\profile"), "about:blank");
        assert!(!normal
            .iter()
            .any(|a| a.starts_with("--remote-debugging-port")));
    }

    #[test]
    fn nul_framed_messages_are_split() {
        let mut pending = b"{\"id\":1,\"result\":{}}\0{\"id\":2}".to_vec();
        let first = take_message(&mut pending).unwrap();
        assert_eq!(first["id"], 1);
        assert!(take_message(&mut pending).is_none());
        pending.push(0);
        assert_eq!(take_message(&mut pending).unwrap()["id"], 2);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "abre um navegador real"]
    fn browser_forgets_the_session_before_closing() {
        let browser = find_chromium_browser().expect("navegador Chromium");
        let base = tempfile::tempdir().unwrap();
        let profile = base.path().join("perfil");
        std::fs::create_dir_all(&profile).unwrap();
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile).unwrap();
        let expires = now_s() + 86_400.0;
        let cookie = json!({ "name": "SAPISID", "value": "falso", "domain": ".youtube.com", "path": "/", "secure": true, "expires": expires });
        cdp.send_with("Storage.setCookies", json!({ "cookies": [cookie] }))
            .unwrap();
        assert!(has_strong_cookies(&cdp.cookies().unwrap(), now_s()));
        assert!(close_browser(&mut child, cdp));
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile).unwrap();
        assert!(has_strong_cookies(&cdp.cookies().unwrap(), now_s()));
        assert!(cdp.forget_session());
        assert!(close_browser(&mut child, cdp));
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile).unwrap();
        assert!(cdp.cookies().unwrap().is_empty());
        assert!(close_browser(&mut child, cdp));
    }

    #[cfg(windows)]
    fn folder_size(dir: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        entries
            .flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => folder_size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "abre um navegador real e usa a rede"]
    fn browser_clears_its_cache_before_closing() {
        let browser = find_chromium_browser().expect("navegador Chromium");
        let base = tempfile::tempdir().unwrap();
        let profile = base.path().join("perfil");
        std::fs::create_dir_all(&profile).unwrap();
        let mut child =
            launch(&browser.executable, &profile, "https://music.youtube.com/").unwrap();
        std::thread::sleep(Duration::from_secs(15));
        close_windows(child.id());
        if !wait_exit(&mut child, Duration::from_secs(5)) {
            kill_tree(&mut child);
            wait_exit(&mut child, Duration::from_secs(3));
        }
        let cache = profile.join("Default").join("Cache");
        let (cache_before, all_before) = (folder_size(&cache), folder_size(&profile));
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile).unwrap();
        let started = Instant::now();
        assert!(cdp.clear_cache(true).is_some());
        let took = started.elapsed();
        assert!(close_browser(&mut child, cdp));
        let (cache_after, all_after) = (folder_size(&cache), folder_size(&profile));
        println!(
            "cache {cache_before} -> {cache_after}; perfil {all_before} -> {all_after}; {took:?}"
        );
        assert!(
            cache_before > 2_000_000,
            "página não carregou: {cache_before}"
        );
        assert!(cache_after < cache_before);
        let pages = std::fs::read_dir(cache.join("Cache_Data"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("f_"))
            .count();
        assert_eq!(pages, 0);
    }

    #[test]
    fn unfinished_login_without_a_browser_stays_marked() {
        let base = tempfile::tempdir().unwrap();
        assert!(wipe_profiles(base.path(), &[PENDING, KEPT]));
        assert!(wipe_profiles(&base.path().join("nada"), &[PENDING, KEPT]));
        let file = base.path().join("arquivo");
        std::fs::write(&file, b"x").unwrap();
        assert!(!wipe_profiles(&file, &[PENDING, KEPT]));
        let marker = base.path().join("googlechrome.pending");
        std::fs::create_dir_all(base.path().join("googlechrome")).unwrap();
        std::fs::write(&marker, r"C:\nada\chrome.exe").unwrap();
        assert!(!wipe_profiles(base.path(), &[PENDING, KEPT]));
        assert!(marker.exists());
        std::fs::remove_dir_all(base.path().join("googlechrome")).unwrap();
        assert!(wipe_profiles(base.path(), &[PENDING, KEPT]));
        assert!(!marker.exists());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "abre um navegador real"]
    fn interrupted_login_is_wiped_and_the_folder_is_reused() {
        use std::os::windows::fs::OpenOptionsExt;

        let browser = find_chromium_browser().expect("navegador Chromium");
        let base = tempfile::tempdir().unwrap();
        let profile = LoginProfile::new(base.path(), &browser);
        let cookie = json!({ "name": "SAPISID", "value": "falso", "domain": ".youtube.com", "path": "/", "secure": true, "expires": now_s() + 86_400.0 });
        for _ in 0..2 {
            profile.begin(&browser.executable).unwrap();
            let held = profile.path.join("preso");
            let lock = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .share_mode(0)
                .open(&held)
                .unwrap();
            let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile.path).unwrap();
            assert!(cdp.cookies().unwrap().is_empty());
            cdp.send_with("Storage.setCookies", json!({ "cookies": [cookie] }))
                .unwrap();
            assert!(close_browser(&mut child, cdp));
            assert!(profile.marker.exists());
            assert!(wipe_profiles(base.path(), &[PENDING, KEPT]));
            assert!(!profile.marker.exists());
            assert!(held.exists());
            drop(lock);
        }
        profile.begin(&browser.executable).unwrap();
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile.path).unwrap();
        assert!(cdp.cookies().unwrap().is_empty());
        assert!(profile.in_use());
        assert!(renew_in(base.path(), "about:blank").is_none());
        assert!(!profile.finish(&browser.executable));
        assert!(profile.marker.exists());
        assert!(close_browser(&mut child, cdp));
        assert!(!profile.in_use());
        assert!(profile.keep(&browser.executable));
        profile.begin(&browser.executable).unwrap();
        let (mut child, mut cdp) = launch_pipe(&browser.executable, &profile.path).unwrap();
        assert!(cdp.cookies().unwrap().is_empty());
        assert!(close_browser(&mut child, cdp));
        assert!(profile.finish(&browser.executable));
        assert!(!profile.kept.exists());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "abre um navegador real e usa a rede"]
    fn renewal_reaches_google_without_a_window() {
        let root = std::env::var_os("YIMUSIC_LOGIN_ROOT").map(PathBuf::from);
        let base = tempfile::tempdir().unwrap();
        let root = root.unwrap_or_else(|| {
            let browser = find_chromium_browser().expect("navegador Chromium");
            LoginProfile::new(base.path(), &browser)
                .begin(&browser.executable)
                .unwrap();
            base.path().to_owned()
        });
        let marker = markers(&root, PENDING).remove(0);
        let executable = PathBuf::from(std::fs::read_to_string(&marker).unwrap().trim());
        let (mut child, mut cdp) = launch_pipe(&executable, &marker.with_extension("")).unwrap();
        let renewed = cdp.renewed_session(LOGIN_URL, RENEW_TIMEOUT).is_some();
        let place = cdp.whereabouts();
        assert!(close_browser(&mut child, cdp));
        println!("renovou: {renewed}; {place}");
        assert!(place.contains("google.com/") || place.contains("youtube.com/"));
        assert_eq!(renewed, place.contains("cookies de conta: true"));
    }

    #[test]
    fn a_kept_session_outlives_the_login_until_it_is_wiped() {
        let base = tempfile::tempdir().unwrap();
        let profile = LoginProfile::at(base.path().join("googlechrome"));
        std::fs::create_dir_all(&profile.path).unwrap();
        std::fs::write(&profile.marker, r"C:\nada\chrome.exe").unwrap();
        assert!(profile.keep(Path::new(r"C:\nada\chrome.exe")));
        assert!(profile.path.exists() && !profile.marker.exists());
        assert_eq!(markers(base.path(), KEPT).len(), 1);
        assert!(wipe_profiles(base.path(), &[PENDING]));
        assert!(profile.kept.exists());
        std::fs::write(&profile.marker, r"C:\nada\chrome.exe").unwrap();
        std::fs::remove_dir_all(&profile.path).unwrap();
        assert!(wipe_profiles(base.path(), &[PENDING, KEPT]));
        assert!(!profile.kept.exists() && !profile.marker.exists());
        assert!(renew_in(base.path(), "about:blank").is_none());
    }

    #[test]
    fn profile_cleanup_removes_only_prefixed_dirs() {
        let base = tempfile::tempdir().unwrap();
        let stale = base.path().join(format!("{PROFILE_PREFIX}stale"));
        let other = base.path().join("outro");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        assert!(remove_profile_dirs(base.path(), None));
        assert!(!stale.exists());
        assert!(other.exists());
    }

    #[test]
    fn profile_cleanup_respects_age() {
        let base = tempfile::tempdir().unwrap();
        let fresh = base.path().join(format!("{PROFILE_PREFIX}fresh"));
        std::fs::create_dir_all(&fresh).unwrap();
        assert!(remove_profile_dirs(
            base.path(),
            Some(Duration::from_secs(60 * 60))
        ));
        assert!(fresh.exists(), "perfil recente não é removido");
        assert!(remove_profile_dirs(base.path(), None));
        assert!(!fresh.exists());
    }
}
