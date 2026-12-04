use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use yimusic_types::AppError;

use crate::state::AppState;
use crate::{main_only, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

const TRAY_ID: &str = "main";
pub const START_MINIMIZED_ARG: &str = "--start-minimized";

#[derive(Clone, Default, PartialEq)]
struct Playback {
    playing: bool,
    has_track: bool,
    title: String,
    artist: String,
    progress: f64,
}

pub struct Desktop {
    playback: Mutex<Playback>,
    close_to_tray: AtomicBool,
    ask_on_close: AtomicBool,
    taskbar_progress: AtomicBool,
    notifications: AtomicBool,
    pub quitting: AtomicBool,
    tray: AtomicBool,
    ready: AtomicBool,
}

/// O que fazer quando a janela principal pede para fechar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosePolicy {
    /// Encerra o processo.
    Quit,
    /// Esconde a janela e mantém a reprodução.
    Hide,
    /// Abre o aviso e espera a escolha do usuário.
    Ask,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            playback: Mutex::new(Playback {
                progress: -1.0,
                ..Playback::default()
            }),
            close_to_tray: AtomicBool::new(false),
            ask_on_close: AtomicBool::new(true),
            taskbar_progress: AtomicBool::new(true),
            notifications: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            tray: AtomicBool::new(false),
            ready: AtomicBool::new(false),
        }
    }
}

fn locked(app: &AppHandle) -> bool {
    app.state::<AppState>().lock().is_locked()
}

fn clean(s: &str, max: usize) -> String {
    yimusic_core::service::clean_text(s, max)
}

pub fn send_action(app: &AppHandle, action: &str) {
    if !matches!(action, "play" | "pause" | "toggle" | "next" | "previous") || locked(app) {
        return;
    }
    let _ = app.emit_to(MAIN_WINDOW, crate::player::events::MEDIA_ACTION, action);
}

pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    app.state::<Desktop>()
        .quitting
        .store(true, Ordering::Relaxed);
    app.exit(0);
}

impl Desktop {
    fn snapshot(&self) -> Playback {
        self.playback
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn install_tray(app: &AppHandle) {
        let Some(icon) = app.default_window_icon().cloned() else {
            return;
        };
        let built = TrayIconBuilder::with_id(TRAY_ID)
            .icon(icon)
            .tooltip("YiMusic")
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_window(tray.app_handle());
                }
            })
            .on_menu_event(|app, event| match event.id().as_ref() {
                "show" => show_window(app),
                "quit" => quit(app),
                a => send_action(app, a),
            })
            .build(app);
        if built.is_ok() {
            app.state::<Desktop>().tray.store(true, Ordering::Relaxed);
        } else {
            tracing::warn!("bandeja indisponível");
        }
        Self::refresh(app);
    }

    fn update_tray(app: &AppHandle, p: &Playback, locked: bool) {
        let Some(tray) = app.tray_by_id(TRAY_ID) else {
            return;
        };
        let has = p.has_track && !locked;
        let label = if locked {
            "Bloqueado".to_owned()
        } else if p.has_track {
            if p.artist.is_empty() {
                p.title.clone()
            } else {
                format!("{} — {}", p.title, p.artist)
            }
        } else {
            "Nada tocando".to_owned()
        };
        let tip: String = format!("YiMusic\n{label}").chars().take(127).collect();
        let _ = tray.set_tooltip(Some(tip));
        let menu = (|| -> tauri::Result<Menu<tauri::Wry>> {
            let short: String = label.chars().take(60).collect();
            Menu::with_items(
                app,
                &[
                    &MenuItem::with_id(app, "label", short, false, None::<&str>)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(
                        app,
                        "toggle",
                        if p.playing { "Pausar" } else { "Tocar" },
                        has,
                        None::<&str>,
                    )?,
                    &MenuItem::with_id(app, "next", "Próxima", has, None::<&str>)?,
                    &MenuItem::with_id(app, "previous", "Anterior", has, None::<&str>)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "show", "Mostrar o YiMusic", true, None::<&str>)?,
                    &MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?,
                ],
            )
        })();
        if let Ok(m) = menu {
            let _ = tray.set_menu(Some(m));
        }
    }

    fn update_progress(&self, app: &AppHandle, p: &Playback, locked: bool) {
        let Some(w) = app.get_webview_window(MAIN_WINDOW) else {
            return;
        };
        let hide = !self.taskbar_progress.load(Ordering::Relaxed)
            || !p.has_track
            || p.progress < 0.0
            || locked;
        let state = if hide {
            ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            }
        } else {
            ProgressBarState {
                status: Some(if p.playing {
                    ProgressBarStatus::Normal
                } else {
                    ProgressBarStatus::Paused
                }),
                progress: Some((p.progress.min(1.0) * 100.0).round() as u64),
            }
        };
        let _ = w.set_progress_bar(state);
    }

    pub fn refresh(app: &AppHandle) {
        let d = app.state::<Desktop>();
        let p = d.snapshot();
        let locked = locked(app);
        Self::update_tray(app, &p, locked);
        thumbar::update(app, p.has_track && !locked, p.playing);
        d.update_progress(app, &p, locked);
    }

    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::Relaxed);
    }

    pub fn has_tray(&self) -> bool {
        self.tray.load(Ordering::Relaxed)
    }

    pub fn close_policy(&self) -> ClosePolicy {
        if self.quitting.load(Ordering::Relaxed)
            || !self.ready.load(Ordering::Relaxed)
            || !self.tray.load(Ordering::Relaxed)
        {
            return ClosePolicy::Quit;
        }
        if self.ask_on_close.load(Ordering::Relaxed) {
            ClosePolicy::Ask
        } else if self.close_to_tray.load(Ordering::Relaxed) {
            ClosePolicy::Hide
        } else {
            ClosePolicy::Quit
        }
    }
}

#[tauri::command]
pub fn window_hide_to_tray(window: WebviewWindow, d: State<'_, Desktop>) -> CmdResult<()> {
    main_only(&window)?;
    if !d.has_tray() {
        return Err(AppError::new("unavailable", "Bandeja indisponível."));
    }
    window
        .hide()
        .map_err(|e| AppError::new("window", e.to_string()))
}

#[tauri::command]
pub fn window_quit(app: AppHandle, window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    quit(&app);
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn desktop_playback(
    app: AppHandle,
    window: WebviewWindow,
    d: State<'_, Desktop>,
    playing: bool,
    has_track: bool,
    title: String,
    artist: String,
    progress: f64,
) -> CmdResult<()> {
    main_only(&window)?;
    let next = Playback {
        playing,
        has_track,
        title: clean(&title, 120),
        artist: clean(&artist, 120),
        progress: if progress.is_finite() {
            progress.clamp(-1.0, 1.0)
        } else {
            -1.0
        },
    };
    let changed = {
        let mut p = d.playback.lock().unwrap_or_else(|e| e.into_inner());
        let changed = (p.playing, p.has_track, &p.title, &p.artist)
            != (next.playing, next.has_track, &next.title, &next.artist);
        *p = next.clone();
        changed
    };
    let locked = locked(&app);
    if changed {
        Desktop::update_tray(&app, &next, locked);
        thumbar::update(&app, next.has_track && !locked, next.playing);
    }
    d.update_progress(&app, &next, locked);
    Ok(())
}

#[tauri::command]
pub fn desktop_prefs(
    app: AppHandle,
    window: WebviewWindow,
    d: State<'_, Desktop>,
    close_to_tray: bool,
    ask_on_close: bool,
    taskbar_progress: bool,
    desktop_notifications: bool,
) -> CmdResult<()> {
    main_only(&window)?;
    d.close_to_tray.store(close_to_tray, Ordering::Relaxed);
    d.ask_on_close.store(ask_on_close, Ordering::Relaxed);
    d.taskbar_progress
        .store(taskbar_progress, Ordering::Relaxed);
    d.notifications
        .store(desktop_notifications, Ordering::Relaxed);
    let p = d.snapshot();
    d.update_progress(&app, &p, locked(&app));
    Ok(())
}

#[tauri::command]
pub fn desktop_notify_track(
    app: AppHandle,
    window: WebviewWindow,
    d: State<'_, Desktop>,
    title: String,
    artist: String,
) -> CmdResult<bool> {
    main_only(&window)?;
    let title = clean(&title, 120);
    if !d.notifications.load(Ordering::Relaxed)
        || locked(&app)
        || title.is_empty()
        || window.is_focused().unwrap_or(true)
            && window.is_visible().unwrap_or(false)
            && !window.is_minimized().unwrap_or(false)
    {
        return Ok(false);
    }
    let artist = clean(&artist, 120);
    use tauri_plugin_notification::NotificationExt;
    Ok(app
        .notification()
        .builder()
        .title(title)
        .body(if artist.is_empty() {
            "YiMusic".to_owned()
        } else {
            artist
        })
        .show()
        .is_ok())
}

#[derive(Serialize)]
pub struct LoginItem {
    supported: bool,
    enabled: bool,
    minimized: bool,
}

#[tauri::command]
pub fn desktop_get_login_item(window: WebviewWindow) -> CmdResult<LoginItem> {
    main_only(&window)?;
    Ok(login_item::get())
}

#[tauri::command]
pub fn desktop_set_login_item(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
    minimized: bool,
) -> CmdResult<LoginItem> {
    main_only(&window)?;
    crate::auth::ensure_unlocked(&state)?;
    login_item::set(enabled, enabled && minimized);
    Ok(login_item::get())
}

#[cfg(windows)]
mod login_item {
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    use super::{LoginItem, START_MINIMIZED_ARG};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn value_name() -> &'static str {
        if cfg!(debug_assertions) {
            "YiMusic-rust-dev"
        } else {
            "YiMusic"
        }
    }

    fn read() -> Option<String> {
        let (key, name) = (wide(RUN_KEY), wide(value_name()));
        let mut buf = vec![0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: buffers válidos, tamanho em bytes informado
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        (rc == 0).then(|| {
            let n = (len as usize / 2).saturating_sub(1);
            String::from_utf16_lossy(&buf[..n.min(buf.len())])
        })
    }

    pub fn get() -> LoginItem {
        let exe = std::env::current_exe().ok();
        match read() {
            Some(cmd) => super::login_item_from_cmd(&cmd, exe.as_deref()),
            None => LoginItem {
                supported: true,
                enabled: false,
                minimized: false,
            },
        }
    }

    pub fn set(enabled: bool, minimized: bool) {
        let (key, name) = (wide(RUN_KEY), wide(value_name()));
        if !enabled {
            // SAFETY: strings terminadas em zero
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut cmd = format!("\"{}\"", exe.display());
        if minimized {
            cmd.push(' ');
            cmd.push_str(START_MINIMIZED_ARG);
        }
        let data = wide(&cmd);
        // SAFETY: dados REG_SZ terminados em zero, tamanho em bytes
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
    }
}

#[cfg(not(windows))]
mod login_item {
    use super::LoginItem;
    pub fn get() -> LoginItem {
        LoginItem {
            supported: false,
            enabled: false,
            minimized: false,
        }
    }
    pub fn set(_: bool, _: bool) {}
}

#[cfg(windows)]
mod thumbar {
    use std::sync::{Mutex, OnceLock};

    use tauri::{AppHandle, Manager};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THBF_DISABLED,
        THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, HICON, ICONINFO, WM_COMMAND,
    };

    use crate::MAIN_WINDOW;

    const IDS: [u32; 3] = [4101, 4102, 4103];
    static APP: OnceLock<AppHandle> = OnceLock::new();

    struct Icons {
        play: HICON,
        pause: HICON,
        next: HICON,
        previous: HICON,
    }
    // SAFETY: HICON é um handle de processo; usado só na thread principal
    unsafe impl Send for Icons {}

    struct State {
        list: Option<ITaskbarList3>,
        added: bool,
        icons: Option<Icons>,
        last: Option<(bool, bool)>,
    }
    // SAFETY: acessado só na thread principal (run_on_main_thread)
    unsafe impl Send for State {}
    static STATE: Mutex<State> = Mutex::new(State {
        list: None,
        added: false,
        icons: None,
        last: None,
    });

    fn glyph(kind: &str) -> HICON {
        const N: usize = 32;
        const S: usize = 4;
        let tri = |x: f64, y: f64, a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
            let d = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
                (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1)
            };
            let (d1, d2, d3) = (d((x, y), a, b), d((x, y), b, c), d((x, y), c, a));
            !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        };
        let rect = |x: f64, y: f64, x0: f64, y0: f64, x1: f64, y1: f64| {
            x >= x0 && x <= x1 && y >= y0 && y <= y1
        };
        let hit = |x: f64, y: f64| match kind {
            "play" => tri(x, y, (0.3, 0.2), (0.3, 0.8), (0.8, 0.5)),
            "pause" => rect(x, y, 0.27, 0.2, 0.43, 0.8) || rect(x, y, 0.57, 0.2, 0.73, 0.8),
            "next" => {
                tri(x, y, (0.22, 0.22), (0.22, 0.78), (0.64, 0.5))
                    || rect(x, y, 0.66, 0.22, 0.78, 0.78)
            }
            _ => {
                tri(x, y, (0.78, 0.22), (0.78, 0.78), (0.36, 0.5))
                    || rect(x, y, 0.22, 0.22, 0.34, 0.78)
            }
        };
        let mut px = vec![0u8; N * N * 4];
        for py in 0..N {
            for pxx in 0..N {
                let mut n = 0;
                for sy in 0..S {
                    for sx in 0..S {
                        let x = (pxx as f64 + (sx as f64 + 0.5) / S as f64) / N as f64;
                        let y = (py as f64 + (sy as f64 + 0.5) / S as f64) / N as f64;
                        if hit(x, y) {
                            n += 1;
                        }
                    }
                }
                let a = (255 * n / (S * S)) as u8;
                let i = (py * N + pxx) * 4;
                px[i..i + 4].copy_from_slice(&[a, a, a, a]);
            }
        }
        let mask = [0u8; N * N / 8];
        // SAFETY: buffers do tamanho declarado; bitmaps liberados depois de criar o ícone
        unsafe {
            let color = CreateBitmap(N as i32, N as i32, 1, 32, Some(px.as_ptr().cast()));
            let maskb = CreateBitmap(N as i32, N as i32, 1, 1, Some(mask.as_ptr().cast()));
            let info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: maskb,
                hbmColor: color,
            };
            let icon = CreateIconIndirect(&info).unwrap_or_default();
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(maskb.into());
            icon
        }
    }

    fn tooltip(s: &str) -> [u16; 260] {
        let mut out = [0u16; 260];
        for (i, c) in s.encode_utf16().take(259).enumerate() {
            out[i] = c;
        }
        out
    }

    unsafe extern "system" fn subclass(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_COMMAND && ((wp.0 >> 16) & 0xffff) as u32 == THBN_CLICKED {
            let id = (wp.0 & 0xffff) as u32;
            if let Some(app) = APP.get() {
                let action = match id {
                    4101 => "previous",
                    4102 => "toggle",
                    4103 => "next",
                    _ => "",
                };
                super::send_action(app, action);
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }

    fn apply(app: &AppHandle, enabled: bool, playing: bool) {
        let Some(w) = app.get_webview_window(MAIN_WINDOW) else {
            return;
        };
        let Ok(hwnd) = w.hwnd() else {
            return;
        };
        let hwnd = HWND(hwnd.0);
        let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if st.last == Some((enabled, playing)) && st.added {
            return;
        }
        // SAFETY: chamadas COM/Win32 na thread principal da janela
        unsafe {
            if st.list.is_none() {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let Ok(list) =
                    CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                else {
                    return;
                };
                if list.HrInit().is_err() {
                    return;
                }
                let _ = APP.set(app.clone());
                let _ = SetWindowSubclass(hwnd, Some(subclass), 1, 0);
                st.list = Some(list);
            }
            let icons = st.icons.get_or_insert_with(|| Icons {
                play: glyph("play"),
                pause: glyph("pause"),
                next: glyph("next"),
                previous: glyph("previous"),
            });
            let flags = if enabled { THBF_ENABLED } else { THBF_DISABLED };
            let mk = |id: u32, icon: HICON, tip: &str| THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                iBitmap: 0,
                hIcon: icon,
                szTip: tooltip(tip),
                dwFlags: flags,
            };
            let buttons = [
                mk(IDS[0], icons.previous, "Anterior"),
                mk(
                    IDS[1],
                    if playing { icons.pause } else { icons.play },
                    if playing { "Pausar" } else { "Tocar" },
                ),
                mk(IDS[2], icons.next, "Próxima"),
            ];
            let list = st.list.clone().expect("lista criada acima");
            let ok = if st.added {
                list.ThumbBarUpdateButtons(hwnd, &buttons).is_ok()
            } else {
                list.ThumbBarAddButtons(hwnd, &buttons).is_ok()
            };
            if ok {
                st.added = true;
                st.last = Some((enabled, playing));
            }
        }
    }

    pub fn update(app: &AppHandle, enabled: bool, playing: bool) {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || apply(&a, enabled, playing));
    }
}

#[cfg(not(windows))]
mod thumbar {
    pub fn update(_: &tauri::AppHandle, _: bool, _: bool) {}
}

#[cfg(windows)]
fn login_item_from_cmd(cmd: &str, current_exe: Option<&std::path::Path>) -> LoginItem {
    let parsed = yimusic_core::browser_login::parse_browser_command(cmd);
    let enabled = current_exe
        .and_then(|p| p.to_str())
        .is_some_and(|exe| !parsed.is_empty() && parsed.eq_ignore_ascii_case(exe));
    LoginItem {
        supported: true,
        enabled,
        minimized: enabled && cmd.contains(START_MINIMIZED_ARG),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(tray: bool, ask: bool, to_tray: bool) -> Desktop {
        let d = Desktop::default();
        d.ready.store(true, Ordering::Relaxed);
        d.tray.store(tray, Ordering::Relaxed);
        d.ask_on_close.store(ask, Ordering::Relaxed);
        d.close_to_tray.store(to_tray, Ordering::Relaxed);
        d
    }

    #[test]
    fn close_policy_waits_for_ui_and_tray() {
        let d = Desktop::default();
        assert_eq!(d.close_policy(), ClosePolicy::Quit);
        d.ready.store(true, Ordering::Relaxed);
        assert_eq!(d.close_policy(), ClosePolicy::Quit);
    }

    #[test]
    fn close_policy_asks_by_default() {
        assert_eq!(ready(true, true, false).close_policy(), ClosePolicy::Ask);
        assert_eq!(ready(true, true, true).close_policy(), ClosePolicy::Ask);
    }

    #[test]
    fn close_policy_honors_remembered_action() {
        assert_eq!(ready(true, false, true).close_policy(), ClosePolicy::Hide);
        assert_eq!(ready(true, false, false).close_policy(), ClosePolicy::Quit);
    }

    #[test]
    fn closing_quits_even_before_tray_or_after_quit() {
        let d = ready(true, true, true);
        d.quitting.store(true, Ordering::Relaxed);
        assert_eq!(d.close_policy(), ClosePolicy::Quit);
        assert_eq!(ready(false, true, true).close_policy(), ClosePolicy::Quit);
    }

    #[cfg(windows)]
    #[test]
    fn login_item_checks_current_exe_and_minimized_flag() {
        let exe = std::path::Path::new(r"C:\Program Files\YiMusic\yimusic.exe");
        let matching = super::login_item_from_cmd(
            r#""C:\Program Files\YiMusic\yimusic.exe" --start-minimized"#,
            Some(exe),
        );
        assert!(matching.supported && matching.enabled && matching.minimized);

        let legacy = super::login_item_from_cmd(
            r#""C:\Users\old\AppData\Local\YiMusic\YiMusic.exe" --start-minimized"#,
            Some(exe),
        );
        assert!(legacy.supported && !legacy.enabled && !legacy.minimized);
    }
}
