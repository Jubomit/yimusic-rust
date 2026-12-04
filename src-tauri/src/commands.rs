use std::sync::Arc;

use serde_json::Value;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use yimusic_core::storage::StoreError;
use yimusic_types::AppError;

use crate::state::AppState;
use crate::MAIN_WINDOW;

type CmdResult<T> = Result<T, AppError>;

fn main_only(window: &WebviewWindow) -> CmdResult<()> {
    if window.label() == MAIN_WINDOW {
        Ok(())
    } else {
        Err(AppError::new("forbidden", "Janela não autorizada."))
    }
}

fn window_err(e: tauri::Error) -> AppError {
    AppError::new("window", e.to_string())
}

#[tauri::command]
pub fn app_ready(window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    window.state::<crate::desktop::Desktop>().mark_ready();
    crate::show_main(&window);
    Ok(())
}

#[tauri::command]
pub fn app_log_error(
    window: WebviewWindow,
    state: State<'_, AppState>,
    kind: String,
    message: String,
    stack: Option<String>,
) -> CmdResult<()> {
    main_only(&window)?;
    if !state.rate.allow("app_log_error") {
        return Ok(());
    }
    yimusic_core::logging::write(
        &yimusic_core::paths::data_dir(),
        "frontend",
        &kind,
        &message.chars().take(4000).collect::<String>(),
        &stack
            .unwrap_or_default()
            .chars()
            .take(16000)
            .collect::<String>(),
    );
    Ok(())
}

#[tauri::command]
pub fn app_get_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn app_open_external(
    window: WebviewWindow,
    state: State<'_, AppState>,
    url: String,
) -> CmdResult<()> {
    main_only(&window)?;
    if !state.rate.allow("open_external") {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    if yimusic_core::security::open_external(&url) {
        Ok(())
    } else {
        Err(AppError::invalid())
    }
}

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    window.minimize().map_err(window_err)
}

#[tauri::command]
pub fn window_maximize(window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    if mini_state().active {
        return Ok(());
    }
    if window.is_maximized().map_err(window_err)? {
        window.unmaximize().map_err(window_err)
    } else {
        window.maximize().map_err(window_err)
    }
}

const MINI_W: u32 = 368;
const MINI_H: u32 = 166;
const NORMAL_MIN: (f64, f64) = (1024.0, 680.0);

#[derive(Default)]
struct MiniState {
    active: bool,
    was_maximized: bool,
    normal: Option<(tauri::PhysicalPosition<i32>, tauri::PhysicalSize<u32>)>,
    mini_pos: Option<tauri::PhysicalPosition<i32>>,
}

fn mini_state() -> std::sync::MutexGuard<'static, MiniState> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<MiniState>> = std::sync::OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub fn window_set_mini(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enable: bool,
) -> CmdResult<bool> {
    main_only(&window)?;
    if enable {
        crate::auth::ensure_unlocked(&state)?;
    }
    set_mini(&window, enable)
}

pub fn set_mini(window: &WebviewWindow, enable: bool) -> CmdResult<bool> {
    let mut st = mini_state();
    if enable {
        if st.active {
            return Ok(true);
        }
        st.was_maximized = window.is_maximized().map_err(window_err)?;
        if st.was_maximized {
            window.unmaximize().map_err(window_err)?;
        }
        st.normal = Some((
            window.outer_position().map_err(window_err)?,
            window.inner_size().map_err(window_err)?,
        ));
        let scale = window.scale_factor().unwrap_or(1.0);
        let (w, h) = (
            (f64::from(MINI_W) * scale) as i32,
            (f64::from(MINI_H) * scale) as i32,
        );
        let monitor = window.current_monitor().map_err(window_err)?;
        let pos = match (st.mini_pos, monitor) {
            (Some(p), Some(m)) => {
                let a = m.work_area();
                let (ax, ay) = (a.position.x, a.position.y);
                let (aw, ah) = (a.size.width as i32, a.size.height as i32);
                tauri::PhysicalPosition::new(p.x.clamp(ax, ax + aw - w), p.y.clamp(ay, ay + ah - h))
            }
            (None, Some(m)) => {
                let a = m.work_area();
                let margin = (24.0 * scale) as i32;
                tauri::PhysicalPosition::new(
                    a.position.x + a.size.width as i32 - w - margin,
                    a.position.y + a.size.height as i32 - h - margin,
                )
            }
            (p, None) => p.unwrap_or_default(),
        };
        window
            .set_min_size(Some(tauri::LogicalSize::new(320.0, 150.0)))
            .map_err(window_err)?;
        window
            .set_size(tauri::LogicalSize::new(
                f64::from(MINI_W),
                f64::from(MINI_H),
            ))
            .map_err(window_err)?;
        window.set_position(pos).map_err(window_err)?;
        window.set_resizable(false).map_err(window_err)?;
        window.set_always_on_top(true).map_err(window_err)?;
        st.active = true;
        return Ok(true);
    }
    if st.active {
        st.mini_pos = window.outer_position().ok();
        window.set_always_on_top(false).map_err(window_err)?;
        window.set_resizable(true).map_err(window_err)?;
        window
            .set_min_size(Some(tauri::LogicalSize::new(NORMAL_MIN.0, NORMAL_MIN.1)))
            .map_err(window_err)?;
        if let Some((pos, size)) = st.normal {
            window.set_size(size).map_err(window_err)?;
            window.set_position(pos).map_err(window_err)?;
        }
        if st.was_maximized {
            window.maximize().map_err(window_err)?;
        }
        st.active = false;
    }
    Ok(false)
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    window.close().map_err(window_err)
}

#[tauri::command]
pub fn window_is_maximized(window: WebviewWindow) -> CmdResult<bool> {
    main_only(&window)?;
    window.is_maximized().map_err(window_err)
}

fn store_err(e: StoreError) -> AppError {
    match e {
        StoreError::UnknownKey | StoreError::InvalidValue => AppError::invalid(),
        StoreError::TooLarge => AppError::new("too_large", "Valor grande demais."),
        StoreError::ReadOnly => AppError::new(
            "read_only",
            "O estado salvo não pôde ser lido; gravações estão bloqueadas.",
        ),
    }
}

#[tauri::command]
pub fn store_get_all(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<Value> {
    main_only(&window)?;
    Ok(state.store.get_all())
}

#[tauri::command]
pub async fn store_set(
    window: WebviewWindow,
    state: State<'_, AppState>,
    key: String,
    value: Value,
) -> CmdResult<()> {
    main_only(&window)?;
    let store = Arc::clone(&state.store);
    let sync = Arc::clone(&state.sync);
    let _order = state.store_lock.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        let _local = sync.local_write_guard();
        let old = store.get(&key);
        if old.as_ref() == Some(&value) {
            return Ok(());
        }
        store.set(&key, value.clone()).map_err(store_err)?;
        sync.record_local_change(&key, old.as_ref(), Some(&value));
        Ok(())
    })
    .await
    .map_err(|e| AppError::new("store", e.to_string()))?
}

#[tauri::command]
pub async fn store_remove(
    window: WebviewWindow,
    state: State<'_, AppState>,
    key: String,
) -> CmdResult<()> {
    main_only(&window)?;
    let store = Arc::clone(&state.store);
    let sync = Arc::clone(&state.sync);
    let _order = state.store_lock.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        let _local = sync.local_write_guard();
        let old = store.get(&key);
        store.remove(&key).map_err(store_err)?;
        sync.record_local_change(&key, old.as_ref(), None);
        Ok(())
    })
    .await
    .map_err(|e| AppError::new("store", e.to_string()))?
}

#[tauri::command]
pub async fn ytm_search(
    window: WebviewWindow,
    state: State<'_, AppState>,
    query: String,
) -> CmdResult<yimusic_types::SearchResult> {
    main_only(&window)?;
    crate::auth::ensure_unlocked(&state)?;
    if yimusic_core::service::clean_text(&query, 200).is_empty() {
        return Err(AppError::invalid());
    }
    state.ytm.search(&query).await.map_err(Into::into)
}
