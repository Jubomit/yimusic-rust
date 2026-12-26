use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use yimusic_core::browser_login::{self, LoginError};
use yimusic_core::local::SharedLibrary;
use yimusic_core::security::{Prefs, PrefsStore};
use yimusic_core::service::Ytm;
use yimusic_core::vault::{Session, VaultKind};
use yimusic_types::{containment, is_local_id, store_keys, Account, AppError};
use zeroize::Zeroizing;

use crate::state::AppState;
use crate::{main_only, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

const RENEW_EVERY: Duration = Duration::from_secs(9 * 60);
const RESUME_EXPIRED: &str = "A sessão guardada venceu. Entre com o Google para continuar.";

pub mod events {
    pub const BROWSER_PROGRESS: &str = "auth:browser-login-progress";
}

#[derive(Default)]
pub struct AuthFlows {
    browser: Mutex<Option<Arc<AtomicBool>>>,
    renewed_at: Mutex<Option<Instant>>,
}

impl AuthFlows {
    fn start(slot: &Mutex<Option<Arc<AtomicBool>>>) -> Option<Arc<AtomicBool>> {
        let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
        if s.is_some() {
            return None;
        }
        let flag = Arc::new(AtomicBool::new(false));
        *s = Some(Arc::clone(&flag));
        Some(flag)
    }

    fn finish(slot: &Mutex<Option<Arc<AtomicBool>>>, flag: &Arc<AtomicBool>) {
        let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
        if s.as_ref().is_some_and(|f| Arc::ptr_eq(f, flag)) {
            *s = None;
        }
    }

    fn cancel(slot: &Mutex<Option<Arc<AtomicBool>>>) {
        if let Some(f) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
            f.store(true, Ordering::Relaxed);
        }
    }

    async fn renew_from_browser(&self) -> Option<(Zeroizing<String>, Account)> {
        if !browser_login::has_interrupted_login() && !browser_login::has_kept_session() {
            return None;
        }
        {
            let mut tried = self.renewed_at.lock().unwrap_or_else(|e| e.into_inner());
            if tried.is_some_and(|at| at.elapsed() < RENEW_EVERY) {
                return None;
            }
            *tried = Some(Instant::now());
        }
        let cookie = tauri::async_runtime::spawn_blocking(browser_login::renew_session)
            .await
            .ok()??;
        match Ytm::verify_cookie(&cookie).await {
            Ok(Some(account)) => Some((cookie, account)),
            _ => {
                tracing::warn!("conta: o Google recusou a sessão do navegador de login");
                None
            }
        }
    }

    pub fn cancel_all(&self) {
        Self::cancel(&self.browser);
    }

    pub fn in_progress(&self) -> bool {
        self.browser.lock().map(|s| s.is_some()).unwrap_or(true)
    }
}

fn rate(state: &AppState, command: &'static str) -> CmdResult<()> {
    if state.rate.allow(command) {
        Ok(())
    } else {
        Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ))
    }
}

impl AppState {
    pub fn prefs(&self) -> std::sync::MutexGuard<'_, PrefsStore> {
        self.security.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
pub fn security_get_state(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<Prefs> {
    main_only(&window)?;
    Ok(state.prefs().prefs())
}

#[tauri::command]
pub fn security_set_lyrics_external(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
) -> CmdResult<Prefs> {
    main_only(&window)?;
    rate(&state, "security_set_lyrics_external")?;
    state
        .prefs()
        .set_lyrics_external(enabled)
        .map_err(|e| AppError::new("security", e))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityStatus {
    encryption_available: bool,
    vault_present: bool,
    backend: &'static str,
    cipher: &'static str,
    auth_partition: &'static str,
    renderer_has_cookies: bool,
    dev_tools_enabled: bool,
}

fn security_backend(kind: Option<VaultKind>) -> (&'static str, &'static str) {
    match kind {
        Some(VaultKind::Legacy) => (
            "Windows DPAPI",
            "DPAPI (CryptProtectData, escopo do usuário)",
        ),
        Some(VaultKind::Missing) => ("Sem cofre", "Nenhuma sessão salva"),
        None => (
            "Cofre ilegível",
            "Não foi possível verificar o formato do cofre",
        ),
    }
}

#[tauri::command]
pub fn auth_security_status(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<SecurityStatus> {
    main_only(&window)?;
    let kind = state.ytm.vault_kind();
    let (backend, cipher) = security_backend(kind);
    Ok(SecurityStatus {
        encryption_available: cfg!(windows),
        vault_present: !matches!(kind, Some(VaultKind::Missing)),
        backend,
        cipher,
        auth_partition: "Perfil próprio do app, mantido para renovar a sessão",
        renderer_has_cookies: containment::YOUTUBE_PRIVATE_ENABLED,
        dev_tools_enabled: cfg!(debug_assertions),
    })
}

#[tauri::command]
pub async fn auth_get_account(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<yimusic_types::AccountStatus> {
    main_only(&window)?;
    containment::youtube()?;
    rate(&state, "auth_get_account")?;
    let flows = window.app_handle().state::<AuthFlows>();
    if flows.in_progress() {
        return Ok(yimusic_types::AccountStatus {
            reason: "error".into(),
            ..Default::default()
        });
    }
    let status = state.ytm.account_status().await;
    if status.is_connected {
        if browser_login::has_interrupted_login() {
            tauri::async_runtime::spawn_blocking(browser_login::discard_interrupted_login);
        }
        return Ok(status);
    }
    if !browser_may_help(&status.reason, &state.ytm) {
        return Ok(status);
    }
    let generation = state.ytm.session_generation();
    let Some((cookie, _)) = flows.renew_from_browser().await else {
        return Ok(status);
    };
    if state.ytm.save_cookie(cookie, generation).is_err() {
        return Ok(status);
    }
    tracing::warn!("conta: sessão renovada pelo navegador de login");
    Ok(yimusic_types::AccountStatus {
        renewed: true,
        ..state.ytm.account_status().await
    })
}

fn browser_may_help(reason: &str, ytm: &Ytm) -> bool {
    match reason {
        "signed-out" | "revoked" => true,
        "no-session" | "vault-unreadable" => {
            browser_login::has_interrupted_login() && ytm.paused().is_none()
        }
        _ => false,
    }
}

#[tauri::command]
pub async fn auth_sync_library(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<yimusic_types::AccountStatus> {
    main_only(&window)?;
    containment::youtube()?;
    rate(&state, "auth_sync_library")?;
    Ok(state.ytm.account_status_with(false).await)
}

#[tauri::command]
pub async fn auth_import_cookie(
    window: WebviewWindow,
    state: State<'_, AppState>,
    cookie: String,
) -> CmdResult<Account> {
    main_only(&window)?;
    containment::youtube()?;
    rate(&state, "auth_import_cookie")?;
    let generation = state.ytm.session_generation();
    let account = state.ytm.import_cookie(&cookie, generation).await?;
    tauri::async_runtime::spawn_blocking(browser_login::finish_interrupted_login);
    Ok(account)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LoginResult {
    success: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cancelled: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    reason: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<Account>,
    #[serde(skip_serializing_if = "String::is_empty")]
    browser: String,
}

fn login_fail(reason: &str, error: impl Into<String>) -> LoginResult {
    LoginResult {
        reason: reason.into(),
        error: error.into(),
        ..LoginResult::default()
    }
}

fn cancelled() -> LoginResult {
    LoginResult {
        cancelled: true,
        ..LoginResult::default()
    }
}

#[tauri::command]
pub async fn auth_browser_login(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LoginResult> {
    main_only(&window)?;
    containment::youtube()?;
    rate(&state, "auth_browser_login")?;
    let Some(browser) = browser_login::find_chromium_browser() else {
        return Ok(login_fail("no-browser", "Nenhum navegador Chromium encontrado. Use \"Colar cookies do navegador\" nas opções avançadas."));
    };
    let flows = app.state::<AuthFlows>();
    let Some(flag) = AuthFlows::start(&flows.browser) else {
        return Ok(login_fail(
            "busy",
            "Já há um login pelo navegador em andamento.",
        ));
    };
    let generation = state.ytm.session_generation();
    let (app2, flag2, b2) = (app.clone(), Arc::clone(&flag), browser.clone());
    let captured = tauri::async_runtime::spawn_blocking(move || {
        browser_login::capture_cookies(
            &b2,
            browser_login::LOGIN_URL,
            browser_login::LOGIN_TIMEOUT,
            &flag2,
            |step| {
                let _ = app2.emit_to(MAIN_WINDOW, events::BROWSER_PROGRESS, step);
            },
        )
    })
    .await
    .map_err(|e| AppError::new("auth", e.to_string()));
    let result = finish_browser_login(&app, &flag, captured, &browser.name, generation).await;
    if !result.success {
        let _ = tauri::async_runtime::spawn_blocking(browser_login::finish_interrupted_login).await;
    }
    AuthFlows::finish(&flows.browser, &flag);
    Ok(result)
}

async fn finish_browser_login(
    app: &AppHandle,
    flag: &AtomicBool,
    captured: CmdResult<Result<Zeroizing<String>, LoginError>>,
    browser: &str,
    generation: u64,
) -> LoginResult {
    let cookie = match captured {
        Err(e) => return login_fail("launch-failed", e.message),
        Ok(Err(LoginError::Cancelled)) => return cancelled(),
        Ok(Err(LoginError::Failed { reason, message })) => return login_fail(reason, message),
        Ok(Ok(c)) => c,
    };
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit_to(
        MAIN_WINDOW,
        events::BROWSER_PROGRESS,
        "Validando a conta no YouTube Music...",
    );
    let mut account = None;
    let mut offline = false;
    for attempt in 0..3 {
        if flag.load(Ordering::Relaxed) {
            return cancelled();
        }
        if attempt > 0 {
            let _ = tauri::async_runtime::spawn_blocking(|| {
                std::thread::sleep(Duration::from_millis(1500))
            })
            .await;
        }
        match Ytm::verify_cookie(&cookie).await {
            Ok(Some(acc)) => {
                account = Some(acc);
                break;
            }
            Err(e) if e.kind() == "offline" => offline = true,
            _ => {}
        }
    }
    if flag.load(Ordering::Relaxed) {
        return cancelled();
    }
    let Some(account) = account else {
        return if offline {
            login_fail(
                "offline",
                "Sem conexão para confirmar a sessão. Verifique a internet e tente de novo.",
            )
        } else {
            login_fail(
                "validation-failed",
                "O Google não confirmou a sessão do navegador. Tente novamente.",
            )
        };
    };
    let state = app.state::<AppState>();
    if let Err(e) = state.ytm.save_cookie(cookie, generation) {
        return login_fail("vault-failed", e.message);
    }
    app.state::<crate::web_player::WebPlayer>().destroy(app);
    LoginResult {
        success: true,
        account: Some(account),
        browser: browser.into(),
        ..LoginResult::default()
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct SavedAccount {
    name: String,
    email: String,
    avatar: String,
    is_premium: Option<bool>,
}

fn saved_account(value: Option<Value>) -> Account {
    let saved: SavedAccount = value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    Account {
        name: saved.name,
        email: saved.email,
        avatar: saved.avatar,
        is_premium: saved.is_premium,
        ..Account::default()
    }
}

#[tauri::command]
pub async fn auth_disconnect(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<PurgeReport> {
    main_only(&window)?;
    rate(&state, "auth_disconnect")?;
    state
        .ytm
        .pause(&saved_account(state.store.get(store_keys::ACCOUNT)))?;
    Ok(purge(&app, Purge::Pause).await)
}

#[tauri::command]
pub fn auth_paused_account(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<Option<Account>> {
    main_only(&window)?;
    Ok(state.ytm.paused().map(|p| p.account))
}

#[tauri::command]
pub async fn auth_resume(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LoginResult> {
    main_only(&window)?;
    containment::youtube()?;
    rate(&state, "auth_resume")?;
    let generation = state.ytm.session_generation();
    let Some(paused) = state.ytm.paused() else {
        return Ok(login_fail(
            "no-session",
            "A sessão guardada não pôde ser aberta. Entre com o Google.",
        ));
    };
    let Session::Cookie(mut cookie) = paused.session;
    let mut verified = Ytm::verify_cookie(&cookie).await;
    if matches!(&verified, Ok(None)) || matches!(&verified, Err(e) if e.kind() == "revoked") {
        if let Some((renewed, account)) = app.state::<AuthFlows>().renew_from_browser().await {
            cookie = renewed;
            verified = Ok(Some(account));
        }
    }
    let account = match verified {
        Ok(Some(account)) => account,
        Err(e) if e.kind() == "offline" => {
            return Ok(login_fail(
                "offline",
                "Sem conexão para confirmar a sessão. Verifique a internet e tente de novo.",
            ))
        }
        Ok(None) => return Ok(login_fail("expired", RESUME_EXPIRED)),
        Err(e) if e.kind() == "revoked" => return Ok(login_fail("expired", RESUME_EXPIRED)),
        Err(e) => return Err(e.into()),
    };
    if let Err(e) = state.ytm.save_cookie(cookie, generation) {
        return Ok(login_fail("vault-failed", e.message));
    }
    app.state::<crate::web_player::WebPlayer>().destroy(&app);
    Ok(LoginResult {
        success: true,
        account: Some(account),
        ..LoginResult::default()
    })
}

#[tauri::command]
pub async fn auth_forget_paused(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    main_only(&window)?;
    rate(&state, "auth_forget_paused")?;
    let paused = state.ytm.paused();
    state.ytm.forget_paused()?;
    tauri::async_runtime::spawn_blocking(browser_login::finish_interrupted_login)
        .await
        .map_err(|e| AppError::new("auth", e.to_string()))?;
    if let Some(p) = paused.filter(|_| can_revoke()) {
        Ytm::revoke_remote(&p.session).await;
    }
    Ok(())
}

#[tauri::command]
pub fn auth_cancel_browser_login(app: AppHandle, window: WebviewWindow) -> CmdResult<()> {
    main_only(&window)?;
    AuthFlows::cancel(&app.state::<AuthFlows>().browser);
    Ok(())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PurgeReport {
    success: bool,
    vault: bool,
    player_partition: bool,
    app_session: bool,
    lock_settings: bool,
    downloads: bool,
    local_library: bool,
    sync_data: bool,
    logs: bool,
    browser_profiles: bool,
    remote_revoked: bool,
}

const USER_KEYS: [&str; 8] = [
    store_keys::ACCOUNT,
    store_keys::SESSION,
    store_keys::SEARCH_HISTORY,
    store_keys::HISTORY,
    store_keys::LIKED,
    store_keys::PRIVATE_PLAYLISTS,
    store_keys::LYRICS_OFFSETS,
    store_keys::SAVED_PLAYLISTS,
];

fn own_part(key: &str, value: &Value) -> Option<Value> {
    let id = |v: &Value| {
        v.as_str()
            .or_else(|| v.get("id")?.as_str())
            .is_some_and(is_local_id)
    };
    if key == store_keys::SESSION {
        let queue = value.get("queue")?.as_array()?;
        return queue.iter().all(id).then(|| value.clone());
    }
    match value {
        Value::Array(list) => {
            let kept: Vec<Value> = list.iter().filter(|v| id(v)).cloned().collect();
            (!kept.is_empty()).then_some(Value::Array(kept))
        }
        Value::Object(map) => {
            let kept: serde_json::Map<String, Value> = map
                .iter()
                .filter(|(k, _)| is_local_id(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            (!kept.is_empty()).then_some(Value::Object(kept))
        }
        _ => None,
    }
}

fn can_revoke() -> bool {
    !(cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_NO_REVOKE").is_some())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purge {
    Pause,
    Logout,
    Full,
}

pub async fn purge(app: &AppHandle, mode: Purge) -> PurgeReport {
    let full = mode == Purge::Full;
    let state = app.state::<AppState>();
    app.state::<AuthFlows>().cancel_all();
    let to_revoke = if mode != Purge::Pause && can_revoke() {
        state.ytm.sessions()
    } else {
        Vec::new()
    };
    let vault = mode == Purge::Pause || state.ytm.logout().is_ok();
    app.state::<crate::player::Player>().stop();
    app.state::<crate::web_player::WebPlayer>().destroy(app);
    let downloads = app.state::<crate::downloads::Downloads>();
    let mut report = PurgeReport {
        vault,
        browser_profiles: mode == Purge::Pause || browser_login::purge_profiles(),
        ..PurgeReport::default()
    };
    if full {
        report.downloads = downloads.wipe_all(app);
        report.local_library = app.state::<SharedLibrary>().wipe();
        report.app_session = state.store.wipe();
        report.lock_settings = state.prefs().wipe();
        state.ytm.reset_vault_state();
        report.sync_data = state.sync.wipe();
        report.logs = yimusic_core::logging::wipe(&yimusic_core::paths::data_dir());
        let player_dir = yimusic_core::paths::local_dir().join("webview-player");
        report.player_partition = crate::downloads::remove_dir_now(&player_dir);
        if !report.player_partition {
            crate::downloads::remove_dir_soon(player_dir);
        }
        crate::downloads::remove_dir_soon(
            yimusic_core::paths::local_dir().join("webview-downloader"),
        );
    } else {
        downloads.stop_worker(app);
        crate::downloads::remove_dir_soon(
            yimusic_core::paths::local_dir().join("webview-downloader"),
        );
        let keep: Vec<&str> = store_keys::ALL
            .iter()
            .copied()
            .filter(|k| !USER_KEYS.contains(k))
            .collect();
        let own: Vec<_> = [
            store_keys::HISTORY,
            store_keys::LIKED,
            store_keys::LYRICS_OFFSETS,
            store_keys::SESSION,
        ]
        .into_iter()
        .filter_map(|key| Some((key, own_part(key, &state.store.get(key)?)?)))
        .collect();
        state.store.remove_all_except(&keep);
        for (key, value) in own {
            let _ = state.store.set(key, value);
        }
        report.app_session = state.store.flush().is_ok();
        report.downloads = true;
        report.local_library = true;
        report.logs = true;
        report.player_partition = true;
        report.sync_data = true;
    }
    let data_dir = yimusic_core::paths::data_dir();
    let mut legacy_ok = true;
    if let Some(legacy) = crate::legacy_dir(&data_dir).filter(|dir| dir == &data_dir) {
        legacy_ok &= yimusic_core::migration::shred_legacy_credentials(&legacy);
    }
    if full {
        legacy_ok &= yimusic_core::migration::remove_legacy_storage(&data_dir);
    }
    yimusic_core::migration::mark_done(&data_dir);
    report.success = if full {
        report.vault
            && report.player_partition
            && report.app_session
            && report.lock_settings
            && report.downloads
            && report.local_library
            && report.sync_data
            && report.logs
            && report.browser_profiles
            && legacy_ok
    } else {
        report.vault && report.app_session && report.browser_profiles && legacy_ok
    };
    for s in &to_revoke {
        report.remote_revoked |= Ytm::revoke_remote(s).await;
    }
    report
}

#[tauri::command]
pub async fn auth_logout(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<PurgeReport> {
    main_only(&window)?;
    rate(&state, "auth_logout")?;
    Ok(purge(&app, Purge::Logout).await)
}

#[tauri::command]
pub async fn auth_panic_purge(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<PurgeReport> {
    main_only(&window)?;
    rate(&state, "auth_panic_purge")?;
    Ok(purge(&app, Purge::Full).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logout_keeps_only_what_belongs_to_the_computer() {
        let local = "local-0123456789abcdef";
        let mixed = serde_json::json!([{ "id": local }, { "id": "dQw4w9WgXcQ" }]);
        assert_eq!(
            own_part(store_keys::HISTORY, &mixed),
            Some(serde_json::json!([{ "id": local }]))
        );
        assert_eq!(
            own_part(
                store_keys::LIKED,
                &serde_json::json!([local, "dQw4w9WgXcQ"])
            ),
            Some(serde_json::json!([local]))
        );
        assert_eq!(
            own_part(
                store_keys::LYRICS_OFFSETS,
                &serde_json::json!({ "dQw4w9WgXcQ": 1 })
            ),
            None
        );
        assert_eq!(
            own_part(store_keys::SESSION, &serde_json::json!({ "queue": mixed })),
            None
        );
    }

    #[test]
    fn paused_account_reads_what_the_interface_saved() {
        let account = saved_account(Some(serde_json::json!({
            "isConnected": true,
            "name": "Pessoa",
            "email": "pessoa@example.com",
            "avatar": "https://example.com/a.png",
            "isPremium": true
        })));
        assert_eq!(account.name, "Pessoa");
        assert_eq!(account.is_premium, Some(true));
        assert!(!account.is_connected);
        assert_eq!(saved_account(None), Account::default());
    }

    #[test]
    fn security_status_follows_real_vault_kind() {
        assert_eq!(security_backend(Some(VaultKind::Legacy)).0, "Windows DPAPI");
        assert_eq!(security_backend(None).0, "Cofre ilegível");
        assert_eq!(security_backend(Some(VaultKind::Missing)).0, "Sem cofre");
    }
}
