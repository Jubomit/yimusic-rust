use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use yimusic_core::browser_login::{self, LoginError};
use yimusic_core::security::{Lock, LockResult, LockState};
use yimusic_core::service::Ytm;
use yimusic_core::vault::VaultKind;
use yimusic_types::{store_keys, Account, AppError};
use zeroize::Zeroizing;

use crate::state::AppState;
use crate::MAIN_WINDOW;

type CmdResult<T> = Result<T, AppError>;

pub mod events {
    pub const LOCKED: &str = "security:locked";
    pub const BROWSER_PROGRESS: &str = "auth:browser-login-progress";
}

#[derive(Default)]
pub struct AuthFlows {
    browser: Mutex<Option<Arc<AtomicBool>>>,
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

    pub fn cancel_all(&self) {
        Self::cancel(&self.browser);
    }

    pub fn in_progress(&self) -> bool {
        self.browser.lock().map(|s| s.is_some()).unwrap_or(true)
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn main_only(window: &WebviewWindow) -> CmdResult<()> {
    if window.label() == MAIN_WINDOW {
        Ok(())
    } else {
        Err(AppError::new("forbidden", "Janela não autorizada."))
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

pub fn locked_error() -> AppError {
    AppError::new("locked", "O app está bloqueado.")
}

pub fn ensure_unlocked(state: &AppState) -> CmdResult<()> {
    if state.lock().is_locked() {
        Err(locked_error())
    } else {
        Ok(())
    }
}

impl AppState {
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Lock> {
        self.security.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn notify_lock(app: &AppHandle, locked: bool) {
    if locked {
        if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
            let _ = crate::commands::set_mini(&w, false);
        }
        // SEC-08: sem isto a página remota continuaria tocando e enviando
        // next/play/pause por trás da tela de PIN.
        crate::player::Player::suspend(app);
        app.state::<AppState>().sync.lock_token();
    }
    let _ = app.emit_to(MAIN_WINDOW, events::LOCKED, locked);
    crate::desktop::Desktop::refresh(app);
}

fn after(app: &AppHandle, before: bool, res: LockResult) -> LockResult {
    let now = app.state::<AppState>().lock().is_locked();
    if now != before {
        notify_lock(app, now);
    }
    res
}

#[tauri::command]
pub fn security_get_state(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LockState> {
    main_only(&window)?;
    Ok(state.lock().state())
}

#[tauri::command]
pub fn security_lock(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    let mut lock = state.lock();
    let before = lock.is_locked();
    let res = lock.lock();
    if res.success {
        state.sync.lock_token();
        state.ytm.lock_vault();
    }
    drop(lock);
    Ok(after(&app, before, res))
}

#[tauri::command]
pub async fn security_unlock(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    pin: String,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    if !state.lock().is_locked() {
        return Err(AppError::new(
            "security",
            "O aplicativo já está destravado.",
        ));
    }
    rate(&state, "security_unlock")?;
    let pin = Zeroizing::new(pin);
    let before = state.lock().is_locked();
    let app2 = app.clone();
    let (res, error) = tauri::async_runtime::spawn_blocking(move || {
        let app_state = app2.state::<AppState>();
        let mut lock = app_state.lock();
        let res = lock.unlock(&pin, now_ms());
        if !res.success {
            return (res, None);
        }
        let Some(key) = lock.vault_key().map(|k| Zeroizing::new(*k)) else {
            let _ = lock.lock();
            app_state.ytm.lock_vault();
            return (
                res,
                Some(AppError::new(
                    "vault",
                    "O cofre não devolveu a chave de desbloqueio.",
                )),
            );
        };
        if let Err(e) = app_state.ytm.unlock_vault(&key) {
            let _ = lock.lock();
            app_state.ytm.lock_vault();
            return (
                res,
                Some(AppError::new(
                    "vault",
                    format!("Não foi possível abrir o cofre: {e}"),
                )),
            );
        }
        if let Err(e) = app_state.sync.unlock_with_key(&key) {
            // O cofre abriu; o token de sync pode ser recuperado com novo login.
            tracing::warn!("sync: token não pôde ser aberto no unlock: {e}");
        }
        (res, None)
    })
    .await
    .map_err(|e| AppError::new("security", e.to_string()))?;
    if let Some(error) = error {
        notify_lock(&app, true);
        return Err(error);
    }
    Ok(after(&app, before, res))
}

#[tauri::command]
pub fn security_retry_load(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    rate(&state, "security_retry_load")?;
    let mut lock = state.lock();
    let before = lock.is_locked();
    let res = lock.retry_load();
    if res.state.as_ref().is_some_and(|s| s.locked) {
        state.ytm.lock_vault();
    }
    drop(lock);
    Ok(after(&app, before, res))
}

#[tauri::command]
pub async fn security_set_pin(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    pin: String,
    current_pin: Option<String>,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    rate(&state, "security_set_pin")?;
    let pin = Zeroizing::new(pin);
    let current = Zeroizing::new(current_pin.unwrap_or_default());
    let app2 = app.clone();
    let (res, error) = tauri::async_runtime::spawn_blocking(move || {
        let app_state = app2.state::<AppState>();
        let mut lock = app_state.lock();
        let res = lock.set_pin(&pin, &current, now_ms());
        if res.success {
            if let Some(key) = lock.vault_key().map(|k| Zeroizing::new(*k)) {
                let failure = app_state
                    .ytm
                    .adopt_vault_key(&key)
                    .err()
                    .map(|e| format!("Não foi possível proteger o cofre com o PIN: {e}"))
                    .or_else(|| {
                        app_state.sync.unlock_with_key(&key).err().map(|e| {
                            format!("PIN aplicado, mas o token de sync não foi selado: {e}")
                        })
                    });
                if let Some(message) = failure {
                    // Não deixar a UI acreditar que o PIN protege o cofre se a
                    // re-cifragem/limpeza do legado falhou. Reverte o PIN e
                    // devolve o token de sync ao modo DPAPI.
                    if let Err(e) = app_state.sync.remove_pin_key(&key) {
                        tracing::warn!("sync: token não pôde ser reaberto no rollback do PIN: {e}");
                    }
                    let rollback = lock.remove_pin(&pin, now_ms());
                    if !rollback.success {
                        tracing::error!(
                            "cofre: PIN revertido após falha de adoção também falhou: {:?}",
                            rollback.error
                        );
                    }
                    return (res, Some(AppError::new("vault", message)));
                }
            }
        }
        (res, None)
    })
    .await
    .map_err(|e| AppError::new("security", e.to_string()))?;
    if let Some(error) = error {
        return Err(error);
    }
    Ok(res)
}

#[tauri::command]
pub async fn security_remove_pin(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    current_pin: String,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    ensure_unlocked(&state)?;
    rate(&state, "security_remove_pin")?;
    let current = Zeroizing::new(current_pin);
    let before = state.lock().is_locked();
    let app2 = app.clone();
    let (res, error) = tauri::async_runtime::spawn_blocking(move || {
        let app_state = app2.state::<AppState>();
        let mut lock = app_state.lock();
        if lock.is_locked() {
            return (
                LockResult {
                    success: false,
                    error: Some("O app está bloqueado.".into()),
                    ..LockResult::default()
                },
                None,
            );
        }
        let check = lock.verify_pin(&current, now_ms());
        if !check.success {
            return (check, None);
        }
        let Some(key) = lock.vault_key().map(|k| Zeroizing::new(*k)) else {
            return (lock.remove_pin(&current, now_ms()), None);
        };
        if !app_state.ytm.begin_pin_removal() {
            return (
                LockResult {
                    success: false,
                    error: Some("Já há uma remoção de PIN em andamento.".into()),
                    ..LockResult::default()
                },
                None,
            );
        }
        if let Err(e) = app_state.sync.remove_pin_key(&key) {
            app_state.ytm.end_pin_removal(false);
            return (
                LockResult::default(),
                Some(AppError::new(
                    "sync",
                    format!("Não foi possível abrir o token de sync antes de remover o PIN: {e}"),
                )),
            );
        }
        if let Err(e) = app_state.ytm.downgrade_vault_to_legacy(&key) {
            // O token de sync já está em DPAPI; re-sela enquanto o PIN ainda vale.
            if let Err(e) = app_state.sync.unlock_with_key(&key) {
                tracing::warn!("sync: token não pôde ser re-selado após falha de downgrade: {e}");
            }
            app_state.ytm.end_pin_removal(false);
            return (
                LockResult::default(),
                Some(AppError::new(
                    "vault",
                    format!("Não foi possível reverter o cofre antes de remover o PIN: {e}"),
                )),
            );
        }
        let res = lock.remove_pin(&current, now_ms());
        if !res.success {
            // O cofre já foi rebaixado; se a remoção do PIN falhou, volta o
            // envelope com PIN e re-sela o token.
            if let Err(e) = app_state.ytm.adopt_vault_key(&key) {
                tracing::warn!(
                    "vault: cofre não pôde ser re-selado após falha ao remover PIN: {e}"
                );
            }
            if let Err(e) = app_state.sync.unlock_with_key(&key) {
                tracing::warn!("sync: token não pôde ser re-selado após falha ao remover PIN: {e}");
            }
        }
        app_state.ytm.end_pin_removal(res.success);
        (res, None)
    })
    .await
    .map_err(|e| AppError::new("security", e.to_string()))?;
    if let Some(error) = error {
        return Err(error);
    }
    Ok(after(&app, before, res))
}

#[tauri::command]
pub async fn security_set_auto_lock(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    minutes: u32,
    current_pin: Option<String>,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    rate(&state, "security_set_auto_lock")?;
    let cur = Zeroizing::new(current_pin.unwrap_or_default());
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app2.state::<AppState>()
            .lock()
            .set_auto_lock(minutes, &cur, now_ms())
    })
    .await
    .map_err(|e| AppError::new("security", e.to_string()))
}

#[tauri::command]
pub fn security_set_lyrics_external(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
) -> CmdResult<LockResult> {
    main_only(&window)?;
    rate(&state, "security_set_lyrics_external")?;
    Ok(state.lock().set_lyrics_external(enabled))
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

/// SEC-24: o status vem do formato real do arquivo, não só de "tem PIN".
/// Com PIN e cofre ainda legado, diz que a migração está pendente.
fn security_backend(kind: Option<VaultKind>, pinned: bool) -> (&'static str, &'static str) {
    match kind {
        Some(VaultKind::PinProtected) => (
            "Windows DPAPI + AES-256-GCM",
            "AES-256-GCM com chave mestra embrulhada por Argon2id(PIN); DPAPI por cima",
        ),
        Some(VaultKind::Legacy) if pinned => (
            "Windows DPAPI (migração para AES-256-GCM pendente)",
            "DPAPI até o próximo desbloqueio com PIN, que regrava em AES-256-GCM",
        ),
        Some(VaultKind::Legacy) => (
            "Windows DPAPI",
            "DPAPI (CryptProtectData, escopo do usuário)",
        ),
        Some(VaultKind::Missing) => ("Sem cofre", "Nenhuma sessão salva"),
        // Review #30: falha ao inspecionar não é "sem cofre".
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
    let pinned = state.lock().has_pin();
    let kind = state.ytm.vault_kind();
    let (backend, cipher) = security_backend(kind, pinned);
    Ok(SecurityStatus {
        encryption_available: cfg!(windows),
        vault_present: !matches!(kind, Some(VaultKind::Missing)),
        backend,
        cipher,
        auth_partition: "Perfil temporário apagado após o login",
        renderer_has_cookies: false,
        dev_tools_enabled: cfg!(debug_assertions),
    })
}

#[tauri::command]
pub async fn auth_get_account(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<yimusic_types::AccountStatus> {
    main_only(&window)?;
    if state.lock().is_locked() {
        return Ok(yimusic_types::AccountStatus {
            reason: "app-locked".into(),
            ..Default::default()
        });
    }
    rate(&state, "auth_get_account")?;
    let flows = window.app_handle().state::<AuthFlows>();
    if flows.in_progress() {
        return Ok(yimusic_types::AccountStatus {
            reason: "error".into(),
            ..Default::default()
        });
    }
    Ok(state.ytm.account_status().await)
}

#[tauri::command]
pub async fn auth_sync_library(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<yimusic_types::AccountStatus> {
    main_only(&window)?;
    ensure_unlocked(&state)?;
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
    ensure_unlocked(&state)?;
    rate(&state, "auth_import_cookie")?;
    let generation = state.ytm.session_generation();
    state.ytm.import_cookie(&cookie, generation).await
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
    ensure_unlocked(&state)?;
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
    crate::player::Player::session_changed(app);
    LoginResult {
        success: true,
        account: Some(account),
        browser: browser.into(),
        ..LoginResult::default()
    }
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

pub async fn purge(app: &AppHandle, full: bool, revoke: bool) -> PurgeReport {
    let state = app.state::<AppState>();
    app.state::<AuthFlows>().cancel_all();
    let revoke =
        revoke && !(cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_NO_REVOKE").is_some());
    let to_revoke = if revoke { state.ytm.session() } else { None };
    let vault = state.ytm.logout().is_ok();
    crate::player::Player::destroy_all(app);
    let downloads = app.state::<crate::downloads::Downloads>();
    let mut report = PurgeReport {
        vault,
        browser_profiles: browser_login::purge_profiles(),
        ..PurgeReport::default()
    };
    if full {
        report.downloads = downloads.wipe_all(app);
        report.app_session = state.store.wipe();
        let mut lock = state.lock();
        report.lock_settings = lock.wipe();
        state.ytm.reset_vault_state();
        drop(lock);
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
        // DAT-25-05: o cache de quadros do WebView2 do downloader guarda mídia
        // da sessão; sai também no logout, não só na purga completa.
        crate::downloads::remove_dir_soon(
            yimusic_core::paths::local_dir().join("webview-downloader"),
        );
        let keep: Vec<&str> = store_keys::ALL
            .iter()
            .copied()
            .filter(|k| !USER_KEYS.contains(k))
            .collect();
        state.store.remove_all_except(&keep);
        report.app_session = state.store.flush().is_ok();
        report.downloads = true;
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
            && report.sync_data
            && report.logs
            && report.browser_profiles
            && legacy_ok
    } else {
        report.vault && report.app_session && report.browser_profiles && legacy_ok
    };
    // SEC-14 (review #20): a tela de bloqueio só sai depois do resultado. Com
    // purga incompleta o app continua travado e mostra o que falhou, em vez
    // de desbloquear com dados que sobraram.
    if full && report.success {
        notify_lock(app, false);
    }
    if let Some(s) = to_revoke {
        report.remote_revoked = Ytm::revoke_remote(&s).await;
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
    ensure_unlocked(&state)?;
    rate(&state, "auth_logout")?;
    Ok(purge(&app, false, true).await)
}

#[tauri::command]
pub async fn auth_panic_purge(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<PurgeReport> {
    main_only(&window)?;
    // SEC-14: a purga de pânico existe para o app travado (acesso físico de
    // terceiro). Ela só destrói dados (cofre, chave, PIN, downloads, store),
    // nunca revela nada, então não exige o PIN; o rate limit e a confirmação
    // em dois passos na tela de bloqueio seguram o disparo acidental.
    rate(&state, "auth_panic_purge")?;
    Ok(purge(&app, true, true).await)
}

#[cfg(windows)]
fn idle_seconds() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: estrutura do tamanho declarado
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: sem argumentos
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

#[cfg(windows)]
fn session_locked() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
    };
    let mut buf: *mut u16 = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: saída alocada pelo Windows e liberada com WTSFreeMemory
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut len,
        )
    };
    if ok == 0 || buf.is_null() {
        return false;
    }
    // SAFETY: o Windows devolveu um WTSINFOEXW
    let info = unsafe { &*(buf as *const WTSINFOEXW) };
    let locked = info.Level == 1 && unsafe { info.Data.WTSInfoExLevel1.SessionFlags } == 0;
    // SAFETY: memória do WTSQuerySessionInformationW
    unsafe { WTSFreeMemory(buf.cast()) };
    locked
}

#[cfg(not(windows))]
fn idle_seconds() -> Option<u64> {
    None
}
#[cfg(not(windows))]
fn session_locked() -> bool {
    false
}

pub fn start_auto_lock(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last_wall = SystemTime::now();
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            tick += 1;
            let wall = SystemTime::now();
            let gap = wall.duration_since(last_wall).unwrap_or_default();
            last_wall = wall;
            let state = app.state::<AppState>();
            let minutes = state.lock().auto_lock_minutes();
            if minutes == 0 {
                continue;
            }
            let resumed = gap > Duration::from_secs(30);
            let idle = tick.is_multiple_of(5)
                && idle_seconds().is_some_and(|s| s >= u64::from(minutes) * 60);
            if resumed || idle || session_locked() {
                let changed = {
                    let mut lock = state.lock();
                    let changed = lock.lock_if_enabled();
                    if changed {
                        state.ytm.lock_vault();
                    }
                    changed
                };
                if changed {
                    notify_lock(&app, true);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_status_follows_real_vault_kind() {
        assert_eq!(
            security_backend(Some(VaultKind::PinProtected), true).0,
            "Windows DPAPI + AES-256-GCM"
        );
        assert!(security_backend(Some(VaultKind::Legacy), true)
            .0
            .contains("pendente"));
        assert_eq!(
            security_backend(Some(VaultKind::Legacy), false).0,
            "Windows DPAPI"
        );
        assert_eq!(security_backend(None, true).0, "Cofre ilegível");
        assert_eq!(
            security_backend(Some(VaultKind::Missing), false).0,
            "Sem cofre"
        );
    }
}
