use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{json, Value};

const PROFILE_PREFIX: &str = "yimusic-browser-profile-";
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

pub fn build_cookie_string(cookies: &[CdpCookie], now_s: f64) -> String {
    let mut usable: Vec<&CdpCookie> = cookies
        .iter()
        .filter(|c| is_usable(c, now_s))
        .filter(|c| {
            yimusic_player_free::parse_cookie_string(&format!("{}={}", c.name, c.value))
                == [(c.name.clone(), c.value.clone())]
        })
        .collect();
    usable.sort_by_key(|c| std::cmp::Reverse(c.domain.len()));
    let mut seen = std::collections::HashSet::new();
    let line = usable
        .into_iter()
        .filter(|c| seen.insert(c.name.clone()))
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ");
    yimusic_player_free::parse_cookie_string(&line)
        .into_iter()
        .map(|(n, v)| format!("{n}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn has_strong_cookies(cookies: &[CdpCookie], now_s: f64) -> bool {
    cookies
        .iter()
        .any(|c| is_usable(c, now_s) && STRONG_COOKIE_NAMES.contains(&c.name.as_str()))
}

mod yimusic_player_free {
    fn is_cookie_name(name: &str) -> bool {
        (1..=128).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.!#$%&'*+^`|~-".contains(&b))
    }
    fn is_cookie_value(value: &str) -> bool {
        value.len() <= 4096
            && value
                .bytes()
                .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
    }
    pub fn parse_cookie_string(cookie: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for part in cookie.split(';').map(str::trim_start) {
            let Some(eq) = part.find('=').filter(|e| *e > 0) else {
                continue;
            };
            let (n, v) = (&part[..eq], &part[eq + 1..]);
            if is_cookie_name(n) && is_cookie_value(v) {
                out.push((n.to_owned(), v.to_owned()));
                if out.len() >= 80 {
                    break;
                }
            }
        }
        out
    }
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

pub fn cleanup_stale_profiles() {
    let tmp = std::env::temp_dir();
    let now = SystemTime::now();
    for entry in std::fs::read_dir(&tmp).into_iter().flatten().flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(PROFILE_PREFIX)
        {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > STALE_PROFILE_AGE);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn launch(executable: &Path, profile: &Path, url: &str, debugging: bool) -> std::io::Result<Child> {
    let mut cmd = Command::new(executable);
    cmd.arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--disable-extensions",
            "--disable-component-update",
            "--disable-session-crashed-bubble",
        ]);
    if debugging {
        cmd.args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
            "--disable-background-networking",
        ]);
    }
    cmd.arg(url).spawn()
}

fn kill_tree(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let _ = Command::new("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .output();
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

fn wait_port(profile: &Path, cancel: &AtomicBool) -> Option<u16> {
    let file = profile.join("DevToolsActivePort");
    let end = Instant::now() + CDP_START_TIMEOUT;
    while Instant::now() < end && !cancel.load(Ordering::Relaxed) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Some(port) = text
                .trim_start_matches('\u{feff}')
                .lines()
                .next()
                .and_then(|l| l.trim().parse::<u16>().ok())
                .filter(|p| *p > 0)
            {
                return Some(port);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

fn http_json(url: &str) -> Option<Value> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    rt.block_on(async {
        let r = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .no_proxy()
            .build()
            .ok()?
            .get(url)
            .send()
            .await
            .ok()?;
        r.status().is_success().then_some(())?;
        r.json::<Value>().await.ok()
    })
}

fn wait_json(url: &str, cancel: &AtomicBool) -> Option<Value> {
    let end = Instant::now() + CDP_START_TIMEOUT;
    while Instant::now() < end && !cancel.load(Ordering::Relaxed) {
        if let Some(v) = http_json(url) {
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

struct Cdp {
    ws: tungstenite::WebSocket<std::net::TcpStream>,
    next: u64,
}

impl Cdp {
    fn connect(ws_url: &str) -> Option<Self> {
        let url = reqwest::Url::parse(ws_url).ok()?;
        if url.scheme() != "ws" || url.host_str() != Some("127.0.0.1") {
            return None;
        }
        let stream = std::net::TcpStream::connect(("127.0.0.1", url.port()?)).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let (ws, _) = tungstenite::client(ws_url, stream).ok()?;
        Some(Self { ws, next: 1 })
    }

    fn send(&mut self, method: &str) -> Option<Value> {
        let id = self.next;
        self.next += 1;
        self.ws
            .send(tungstenite::Message::text(
                json!({ "id": id, "method": method }).to_string(),
            ))
            .ok()?;
        loop {
            let msg = self.ws.read().ok()?;
            let Ok(text) = msg.to_text() else { continue };
            let Ok(v) = serde_json::from_str::<Value>(text) else {
                continue;
            };
            if v.get("id").and_then(Value::as_u64) == Some(id) {
                return v.get("result").cloned();
            }
        }
    }

    fn cookies(&mut self) -> Vec<CdpCookie> {
        let r = self
            .send("Network.getAllCookies")
            .or_else(|| self.send("Storage.getCookies"));
        r.and_then(|v| serde_json::from_value(v.get("cookies")?.clone()).ok())
            .unwrap_or_default()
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
) -> Result<String, LoginError> {
    cleanup_stale_profiles();
    let profile = std::env::temp_dir().join(format!(
        "{PROFILE_PREFIX}{:x}{:x}",
        std::process::id(),
        now_s().to_bits()
    ));
    std::fs::create_dir_all(&profile).map_err(|e| fail("launch-failed", e.to_string()))?;
    let result = run_capture(browser, &profile, login_url, timeout, cancel, &progress);
    for _ in 0..5 {
        if std::fs::remove_dir_all(&profile).is_ok() || !profile.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    result
}

fn run_capture(
    browser: &Browser,
    profile: &Path,
    login_url: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: &dyn Fn(&str),
) -> Result<String, LoginError> {
    let mut child = launch(&browser.executable, profile, login_url, false)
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
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
    let mut child = launch(&browser.executable, profile, "about:blank", true)
        .map_err(|e| fail("launch-failed", format!("Falha ao abrir o navegador: {e}")))?;
    let out = read_cookies(profile, cancel);
    if let Some(mut cdp) = out.1 {
        let _ = cdp.send("Browser.close");
    }
    if !wait_exit(&mut child, Duration::from_secs(3)) {
        kill_tree(&mut child);
        wait_exit(&mut child, Duration::from_secs(3));
    }
    out.0
}

fn read_cookies(profile: &Path, cancel: &AtomicBool) -> (Result<String, LoginError>, Option<Cdp>) {
    let Some(port) = wait_port(profile, cancel) else {
        if cancel.load(Ordering::Relaxed) {
            return (Err(LoginError::Cancelled), None);
        }
        return (
            Err(fail(
                "launch-failed",
                "O navegador não abriu a porta de depuração.",
            )),
            None,
        );
    };
    let targets = wait_json(&format!("http://127.0.0.1:{port}/json"), cancel);
    let ws_url = targets
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|t| t.get("type").and_then(Value::as_str) == Some("page"))
                .or_else(|| a.first())
        })
        .and_then(|t| t.get("webSocketDebuggerUrl").and_then(Value::as_str))
        .map(str::to_owned);
    let Some(ws_url) = ws_url else {
        return (
            Err(fail(
                "launch-failed",
                "Nenhuma aba do navegador encontrada.",
            )),
            None,
        );
    };
    let Some(mut cdp) = Cdp::connect(&ws_url) else {
        return (
            Err(fail(
                "launch-failed",
                "Falha ao conectar na depuração do navegador.",
            )),
            None,
        );
    };
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return (Err(LoginError::Cancelled), Some(cdp));
        }
        let cookies = cdp.cookies();
        let now = now_s();
        if has_strong_cookies(&cookies, now) {
            let line = build_cookie_string(&cookies, now);
            if line.contains("SAPISID=") || line.contains("__Secure-3PAPISID=") {
                return (Ok(line), Some(cdp));
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    (
        Err(fail(
            "no-cookies",
            "Não encontrei a sessão do YouTube no navegador. Faça login e tente de novo.",
        )),
        Some(cdp),
    )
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
            build_cookie_string(&cookies, 1000.0),
            "SID=especifico; SAPISID=s"
        );
        assert!(has_strong_cookies(&cookies, 1000.0));
        assert!(!has_strong_cookies(&cookies[..2], 1000.0));
    }
}
