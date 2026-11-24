mod auth;
mod commands;
mod desktop;
mod downloads;
pub mod manifest;
mod player;
mod state;
mod sync_commands;
mod ytm_commands;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::window::Color;
use tauri::{
    Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use yimusic_core::{paths, service::Ytm, storage::Store};
use yimusic_types::events;

use state::AppState;

pub const MAIN_WINDOW: &str = "main";
const STORE_FLUSH_EVERY: Duration = Duration::from_millis(500);
const SHOW_FALLBACK_AFTER: Duration = Duration::from_secs(4);

pub(crate) fn show_main(window: &WebviewWindow) {
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
        if std::env::args().any(|a| a == desktop::START_MINIMIZED_ARG) {
            let _ = window.minimize();
        } else {
            let _ = window.set_focus();
        }
    }
}

fn create_main_window(app: &tauri::App) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("YiMusic")
        .inner_size(1380.0, 880.0)
        .min_inner_size(1024.0, 680.0)
        .center()
        .decorations(false)
        .visible(false)
        .background_color(Color(3, 3, 5, 255))
        .data_directory(paths::local_dir().join("webview-main"))
        .build()
}

pub(crate) fn legacy_dir(data_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        std::env::var_os("YIMUSIC_LEGACY_DIR").map(Into::into)
    } else {
        Some(data_dir.to_path_buf())
    }
}

fn migrate_local_storage(data_dir: &std::path::Path, legacy: Option<&std::path::Path>) {
    let state = data_dir.join(yimusic_core::storage::STATE_FILE);
    let Some(legacy) = legacy.filter(|_| !state.exists()) else {
        return;
    };
    let map = yimusic_core::migration::read_local_storage(legacy);
    if !map.is_empty() {
        let body = serde_json::Value::Object(map).to_string();
        let _ = yimusic_core::util::write_atomic(&state, body.as_bytes());
    }
}

pub fn run() {
    let data_dir = paths::data_dir();
    // Um perfil do WebView já existente indica que o app novo já rodou; não
    // reimportar credenciais antigas nem depois de uma purga pré-marcador.
    let fresh_install = !paths::local_dir().join("webview-main").exists()
        && yimusic_core::migration::should_migrate(&data_dir);
    let legacy_candidate = legacy_dir(&data_dir);
    let legacy = legacy_candidate.as_deref().filter(|_| fresh_install);
    migrate_local_storage(&data_dir, legacy);
    let store = Arc::new(Store::open(&data_dir));
    let flush_store = Arc::clone(&store);
    let security = yimusic_core::security::Lock::open(&data_dir, legacy);
    let pin_active = security.has_pin();
    // Com PIN no primeiro boot, o cofre do Electron só pode ser importado
    // depois do unlock (a chave ainda não existe). Não marca a migração como
    // concluída para não perder essa importação.
    let deferred_legacy = pin_active
        && !yimusic_core::vault::Vault::new(&data_dir).exists()
        && !yimusic_core::migration::done(&data_dir);
    let legacy_for_vault = legacy_candidate
        .as_deref()
        .filter(|_| fresh_install || deferred_legacy);
    let ytm = match Ytm::open(&data_dir, legacy_for_vault, pin_active) {
        Ok(ytm) => Arc::new(ytm),
        Err(e) => {
            let message = format!("falha ao criar clientes HTTP na inicialização: {e}");
            tracing::error!("{message}");
            yimusic_core::logging::write(&data_dir, "backend", "startup", &message, "");
            std::process::exit(1);
        }
    };
    let downloads = match downloads::Downloads::new() {
        Ok(downloads) => downloads,
        Err(e) => {
            let message = format!("falha ao criar cliente HTTP de downloads: {e}");
            tracing::error!("{message}");
            yimusic_core::logging::write(&data_dir, "backend", "startup", &message, "");
            std::process::exit(1);
        }
    };
    let sync = Arc::new(yimusic_core::sync::SyncClient::open(&data_dir));
    let bg_sync = Arc::clone(&sync);
    let bg_sync_store = Arc::clone(&store);
    if !deferred_legacy {
        yimusic_core::migration::mark_done(&data_dir);
    }

    let mut builder = tauri::Builder::default();
    if !cfg!(debug_assertions) || std::env::var_os("YIMUSIC_SINGLE_INSTANCE").is_some() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            desktop::show_window(app);
        }));
    }
    let app = builder
        .plugin(tauri_plugin_notification::init())
        .manage(AppState {
            store: Arc::clone(&store),
            ytm,
            sync,
            rate: yimusic_core::rate::RateLimiter::default(),
            security: std::sync::Mutex::new(security),
            maximized: AtomicBool::new(false),
        })
        .manage(player::Player::new())
        .manage(auth::AuthFlows::default())
        .manage(downloads)
        .manage(desktop::Desktop::default())
        .register_asynchronous_uri_scheme_protocol("yimusic-media", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            let label = ctx.webview_label().to_owned();
            std::thread::spawn(move || {
                responder.respond(downloads::handle_media(&app, &label, &req));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_ready,
            commands::app_get_version,
            commands::app_log_error,
            commands::window_minimize,
            commands::window_maximize,
            commands::window_close,
            commands::window_set_mini,
            commands::window_is_maximized,
            commands::store_get_all,
            commands::store_set,
            commands::store_remove,
            auth::auth_get_account,
            auth::auth_import_cookie,
            auth::auth_logout,
            auth::auth_panic_purge,
            auth::auth_sync_library,
            auth::auth_security_status,
            auth::auth_browser_login,
            auth::auth_cancel_browser_login,
            auth::security_get_state,
            auth::security_lock,
            auth::security_unlock,
            auth::security_retry_load,
            auth::security_set_pin,
            auth::security_remove_pin,
            auth::security_set_auto_lock,
            auth::security_set_lyrics_external,
            commands::app_open_external,
            commands::ytm_search,
            ytm_commands::ytm_home,
            ytm_commands::ytm_library,
            ytm_commands::ytm_liked,
            ytm_commands::ytm_playlist,
            ytm_commands::ytm_album,
            ytm_commands::ytm_artist,
            ytm_commands::ytm_related,
            ytm_commands::ytm_like,
            ytm_commands::ytm_playlist_add,
            ytm_commands::ytm_playlist_remove,
            ytm_commands::ytm_playlist_replace,
            ytm_commands::ytm_playlist_dedupe,
            ytm_commands::ytm_playlist_update,
            ytm_commands::ytm_playlist_delete,
            ytm_commands::ytm_playlist_create,
            ytm_commands::ytm_lyrics,
            ytm_commands::ytm_cover_color,
            player::player_load,
            player::player_preload,
            player::player_cmd,
            player::player_ready,
            player::player_state,
            player::player_spectrum,
            player::player_media_action,
            downloads::downloads_list,
            downloads::downloads_add,
            downloads::downloads_remove,
            downloads::downloads_cancel,
            downloads::downloads_clear,
            downloads::downloads_lyrics,
            downloads::downloads_set_quota,
            downloads::downloads_export_lyrics,
            desktop::desktop_playback,
            desktop::desktop_prefs,
            desktop::desktop_notify_track,
            desktop::desktop_get_login_item,
            desktop::desktop_set_login_item,
            sync_commands::sync_get_status,
            sync_commands::sync_set_url,
            sync_commands::sync_login_google,
            sync_commands::sync_login_password,
            sync_commands::sync_register,
            sync_commands::sync_logout_all,
            sync_commands::sync_cancel_login,
            sync_commands::sync_logout,
            sync_commands::sync_now,
        ])
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<desktop::Desktop>().hide_on_close() {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
            }
            if let WindowEvent::Resized(_) = event {
                let max = window.is_maximized().unwrap_or(false);
                let state = window.state::<AppState>();
                if state.maximized.swap(max, Ordering::Relaxed) != max {
                    let _ = window.emit_to(MAIN_WINDOW, events::WINDOW_MAXIMIZED, max);
                }
            }
        })
        .setup(move |app| {
            yimusic_core::browser_login::cleanup_abandoned_profiles();
            let main = create_main_window(app)?;
            player::Player::start_rotation(app.handle().clone());
            auth::start_auto_lock(app.handle().clone());
            downloads::Downloads::start(app.handle().clone());
            desktop::Desktop::install_tray(app.handle());
            let fallback = main.clone();
            std::thread::spawn(move || {
                std::thread::sleep(SHOW_FALLBACK_AFTER);
                show_main(&fallback);
            });
            std::thread::spawn(move || loop {
                std::thread::sleep(STORE_FLUSH_EVERY);
                if flush_store.is_dirty() {
                    if let Err(e) = flush_store.flush() {
                        tracing::warn!("falha ao gravar state.json: {e}");
                    }
                }
            });
            let sync_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    if bg_sync.is_dirty()
                        && bg_sync.is_connected()
                        && auth::ensure_unlocked(&sync_handle.state::<AppState>()).is_ok()
                    {
                        if let Ok(out) = bg_sync.sync_now(&bg_sync_store).await {
                            if !out.changed_keys.is_empty() {
                                let _ = bg_sync_store.flush();
                            }
                        }
                    }
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("falha ao iniciar o YiMusic");

    app.run(move |app, event| {
        if let RunEvent::Exit = event {
            app.state::<player::Player>().destroy(app);
            app.state::<downloads::Downloads>().stop_worker(app);
            if let Err(e) = store.flush() {
                tracing::warn!("falha ao gravar state.json no fechamento: {e}");
            }
        }
    });
}
