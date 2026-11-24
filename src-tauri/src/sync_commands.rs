use tauri::{State, WebviewWindow};
use yimusic_types::{AppError, SyncOutcome, SyncStatus};

use crate::state::AppState;
use crate::MAIN_WINDOW;

type CmdResult<T> = Result<T, AppError>;

fn guard(window: &WebviewWindow, state: &AppState, command: &'static str) -> CmdResult<()> {
    if window.label() != MAIN_WINDOW {
        return Err(AppError::new("forbidden", "Janela não autorizada."));
    }
    crate::auth::ensure_unlocked(state)?;
    if !state.rate.allow(command) {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    Ok(())
}

#[tauri::command]
pub fn sync_get_status(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_get_status")?;
    Ok(state.sync.status())
}

#[tauri::command]
pub fn sync_set_url(
    window: WebviewWindow,
    state: State<'_, AppState>,
    url: String,
) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_set_url")?;
    state.sync.set_server_url(&url)
}

#[tauri::command]
pub async fn sync_login_google(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_login_google")?;
    state.sync.login_google().await
}

#[tauri::command]
pub async fn sync_login_password(
    window: WebviewWindow,
    state: State<'_, AppState>,
    email: String,
    password: String,
) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_login_password")?;
    state.sync.login_password(&email, &password).await
}

#[tauri::command]
pub async fn sync_register(
    window: WebviewWindow,
    state: State<'_, AppState>,
    email: String,
    password: String,
    name: String,
) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_register")?;
    state.sync.register(&email, &password, &name).await
}

#[tauri::command]
pub async fn sync_logout_all(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_logout_all")?;
    state.sync.logout_all().await
}

#[tauri::command]
pub fn sync_cancel_login(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<()> {
    guard(&window, &state, "sync_cancel_login")?;
    state.sync.cancel_login();
    Ok(())
}

#[tauri::command]
pub fn sync_logout(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<SyncStatus> {
    guard(&window, &state, "sync_logout")?;
    state.sync.logout()
}

#[tauri::command]
pub async fn sync_now(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<SyncOutcome> {
    guard(&window, &state, "sync_now")?;
    let outcome = state.sync.sync_now(&state.store).await?;
    if !outcome.changed_keys.is_empty() {
        let _ = state.store.flush();
    }
    Ok(outcome)
}
