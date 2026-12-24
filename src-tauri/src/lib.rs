mod auth;
mod commands;
mod desktop;
mod downloads;
mod local;
pub mod manifest;
mod player;
#[cfg(windows)]
mod smtc;
mod state;
mod sync_commands;
mod web_player;
mod webview;
mod youtube;
mod ytm_commands;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::window::Color;
use tauri::{
    Emitter, Manager, RunEvent, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use yimusic_core::{paths, service::Ytm, storage::Store};
use yimusic_types::{containment, events};

use state::AppState;

pub const MAIN_WINDOW: &str = "main";
const STORE_FLUSH_EVERY: Duration = Duration::from_millis(500);
const SHOW_FALLBACK_AFTER: Duration = Duration::from_secs(4);

/// Comandos restritos à janela principal recusam qualquer outro rótulo.
pub(crate) fn main_only(window: &WebviewWindow) -> Result<(), yimusic_types::AppError> {
    if window.label() == MAIN_WINDOW {
        Ok(())
    } else {
        Err(yimusic_types::AppError::new(
            "forbidden",
            "Janela não autorizada.",
        ))
    }
}
const SYNC_LOOP_MIN: Duration = Duration::from_secs(2);
const SYNC_LOOP_MAX: Duration = Duration::from_secs(300);

/// Writer do `tracing` que manda cada linha pelo mesmo filtro de segredos do
/// log de erros. Sem isto os `tracing::warn!` do backend não vão para lugar
/// nenhum no build de release.
struct LogWriter {
    dir: PathBuf,
    buf: Vec<u8>,
}

impl LogWriter {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            buf: Vec::new(),
        }
    }

    fn drain_lines(&mut self) {
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
            yimusic_core::logging::write(&self.dir, "backend", "tracing", &text, "");
        }
    }
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(buf);
        self.drain_lines();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if !self.buf.is_empty() {
            let text = String::from_utf8_lossy(&std::mem::take(&mut self.buf)).into_owned();
            yimusic_core::logging::write(&self.dir, "backend", "tracing", &text, "");
        }
        Ok(())
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

fn init_logging(data_dir: &Path) {
    let dir = data_dir.to_path_buf();
    let level = if cfg!(debug_assertions) {
        tracing_subscriber::filter::LevelFilter::INFO
    } else {
        tracing_subscriber::filter::LevelFilter::WARN
    };
    let _ = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_writer(move || LogWriter::new(dir.clone()))
        .try_init();

    let panic_dir = data_dir.to_path_buf();
    static IN_PANIC: AtomicBool = AtomicBool::new(false);
    std::panic::set_hook(Box::new(move |info| {
        // Evita recursão se o próprio logging entrar em panic.
        if IN_PANIC.swap(true, Ordering::AcqRel) {
            return;
        }
        yimusic_core::logging::write(&panic_dir, "backend", "panic", &info.to_string(), "");
        IN_PANIC.store(false, Ordering::Release);
    }));
}

fn next_sync_wait(current: Duration) -> Duration {
    (current * 2).min(SYNC_LOOP_MAX)
}

/// A janela principal só pode navegar para os assets empacotados (ou o dev
/// server). Qualquer outro HTTP(S) abre no navegador do sistema.
pub(crate) fn is_main_app_url(url: &Url) -> bool {
    match (url.scheme(), url.host_str().unwrap_or("")) {
        ("tauri", "localhost") => true,
        ("http" | "https", "tauri.localhost") => true,
        ("http", "localhost" | "127.0.0.1") => cfg!(debug_assertions) && url.port() == Some(1420),
        _ => false,
    }
}

fn is_external_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
}

/// TAU-06: com `withGlobalTauri` desligado, a ponte empacotada usa
/// `__TAURI_INTERNALS__` e `__yimusicBridge__` (apenas na janela local).
/// Também desvia `setAttribute("style")` para a CSSOM, permitindo CSP
/// `style-src 'self'` sem `'unsafe-inline'` (a UI Dioxus define estilos
/// dinamicamente).
const MAIN_SHIM: &str = r#"(function () {
  var internals = function () { return window.__TAURI_INTERNALS__; };
  if (!window.__TAURI__) {
    var listen = function (event, handler) {
      var i = internals();
      return i.invoke("plugin:event|listen", {
        event: event,
        target: { kind: "Any" },
        handler: i.transformCallback(function (raw) { handler(raw); })
      }).then(function (id) {
        return function () {
          return internals().invoke("plugin:event|unlisten", { event: event, eventId: id });
        };
      });
    };
    var bridge = {
      core: { invoke: function () {
        var i = internals();
        return i.invoke.apply(i, arguments);
      } },
      event: { listen: listen }
    };
    Object.defineProperty(window, "__TAURI__", {
      value: bridge,
      configurable: false,
      writable: false
    });
    // Ponte empacotada usada pelo wasm:
    // wasm-bindgen não aceita namespace com ponto/nome composto.
    Object.defineProperty(window, "__yimusicBridge__", {
      value: { listen: listen },
      configurable: false,
      writable: false
    });
  }
  var proto = window.Element && Element.prototype;
  var orig = proto && proto.setAttribute;
  if (proto && typeof orig === "function" && !proto.__yimusicStyleShim) {
    Object.defineProperty(proto, "__yimusicStyleShim", { value: true, configurable: false });
    proto.setAttribute = function (name, value) {
      if (String(name).toLowerCase() === "style") {
        this.style.cssText = String(value);
        return;
      }
      return orig.call(this, name, value);
    };
  }
})();"#;

pub(crate) fn show_main(window: &WebviewWindow) {
    let start_minimized =
        std::env::args_os().any(|a| a == std::ffi::OsStr::new(desktop::START_MINIMIZED_ARG));
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
    }
    if start_minimized {
        let _ = window.minimize();
    } else if !on_second_display() && !window.is_focused().unwrap_or(false) {
        let _ = window.set_focus();
    }
}

fn on_second_display() -> bool {
    cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_SECOND_DISPLAY").is_some()
}

fn move_to_second_display(window: &WebviewWindow) {
    let first = window.primary_monitor().ok().flatten();
    let other = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .find(|m| first.as_ref().is_none_or(|p| p.position() != m.position()));
    if let Some(other) = other {
        let at = other.position();
        let _ = window.set_position(tauri::PhysicalPosition::new(at.x + 20, at.y + 20));
    }
}

fn create_main_window(app: &tauri::App) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()));
    // F8 (só debug): porta CDP explícita para o smoke E2E. O WebView2 158 deixou
    // de abrir a porta só com WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS.
    let builder = match std::env::var("YIMUSIC_MAIN_DEBUG_PORT")
        .ok()
        .filter(|p| cfg!(debug_assertions) && p.parse::<u16>().is_ok())
    {
        Some(port) => builder.additional_browser_args(&format!(
            "--autoplay-policy=no-user-gesture-required \
             --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
             --remote-debugging-port={port}"
        )),
        None => builder,
    };
    builder
        .title("YiMusic")
        .inner_size(1380.0, 880.0)
        .min_inner_size(1024.0, 680.0)
        .center()
        .decorations(false)
        .visible(false)
        .focused(!on_second_display())
        .focusable(!on_second_display())
        .background_color(Color(3, 3, 5, 255))
        .data_directory(paths::local_dir().join("webview-main"))
        .initialization_script(MAIN_SHIM)
        .on_navigation(|url| {
            if is_main_app_url(url) {
                return true;
            }
            if is_external_web(url) {
                yimusic_core::security::open_external(url.as_str());
            }
            false
        })
        .on_new_window(|url, _| {
            if is_external_web(&url) {
                yimusic_core::security::open_external(url.as_str());
            }
            tauri::webview::NewWindowResponse::Deny
        })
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
    init_logging(&data_dir);
    // Um perfil do WebView já existente indica que o app novo já rodou; não
    // reimportar credenciais antigas nem depois de uma purga pré-marcador.
    let fresh_install = !paths::local_dir().join("webview-main").exists()
        && yimusic_core::migration::should_migrate(&data_dir);
    let legacy_candidate = legacy_dir(&data_dir);
    let legacy = legacy_candidate.as_deref().filter(|_| fresh_install);
    migrate_local_storage(&data_dir, legacy);
    let store = Arc::new(Store::open(&data_dir));
    let flush_store = Arc::clone(&store);
    let security = yimusic_core::security::PrefsStore::open(&data_dir, legacy);
    let legacy_for_vault = legacy_candidate
        .as_deref()
        .filter(|_| fresh_install && containment::YOUTUBE_PRIVATE_ENABLED);
    let ytm = match Ytm::open(&data_dir, legacy_for_vault) {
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
    yimusic_core::migration::mark_done(&data_dir);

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
            hidden: AtomicBool::new(false),
            store_lock: tokio::sync::Mutex::new(()),
        })
        .manage(Arc::new(yimusic_core::local::Library::open(
            paths::local_dir().join("library"),
        )))
        .manage(auth::AuthFlows::default())
        .manage(downloads)
        .manage(desktop::Desktop::default())
        .register_asynchronous_uri_scheme_protocol("yimusic-media", |ctx, req, responder| {
            downloads::queue_media(
                ctx.app_handle().clone(),
                ctx.webview_label().to_owned(),
                req,
                responder,
            );
        })
        .register_uri_scheme_protocol("yimusic-youtube", |ctx, req| {
            youtube::serve(ctx.webview_label(), &req)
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
            auth::security_set_lyrics_external,
            commands::app_open_external,
            ytm_commands::ytm_search,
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
            player::player_devices,
            player::player_skip_ad,
            web_player::player_ready,
            web_player::player_state,
            web_player::player_spectrum,
            local::local_list,
            local::local_add,
            local::local_refresh,
            local::local_remove,
            local::local_lyrics,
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
            if window.label().starts_with(web_player::LABEL_PREFIX) {
                if let WindowEvent::Destroyed = event {
                    window
                        .state::<web_player::WebPlayer>()
                        .forget_window(window.label());
                }
                return;
            }
            if window.label() != MAIN_WINDOW {
                return;
            }
            if let WindowEvent::CloseRequested { .. } = event {
                window.app_handle().exit(0);
            }
            if let WindowEvent::Resized(_) = event {
                let max = window.is_maximized().unwrap_or(false);
                let state = window.state::<AppState>();
                let hidden = window.is_minimized().unwrap_or(false);
                if state.hidden.swap(hidden, Ordering::Relaxed) != hidden {
                    let _ = window.emit_to(MAIN_WINDOW, events::WINDOW_HIDDEN, hidden);
                    if let Some(main) = window.app_handle().get_webview_window(MAIN_WINDOW) {
                        webview::set_visible(&main, !hidden);
                    }
                }
                if state.maximized.swap(max, Ordering::Relaxed) != max {
                    let _ = window.emit_to(MAIN_WINDOW, events::WINDOW_MAXIMIZED, max);
                }
            }
        })
        .setup(move |app| {
            yimusic_core::browser_login::cleanup_abandoned_profiles();
            std::thread::spawn(yimusic_core::browser_login::finish_interrupted_login);
            // SEC-22: temporários de credencial/estado esquecidos por crash.
            let swept = yimusic_core::util::sweep_stale_temps(
                &yimusic_core::paths::data_dir(),
                Duration::from_secs(3600),
            );
            if swept > 0 {
                tracing::info!("{swept} temporário(s) antigo(s) removido(s) da pasta de dados");
            }
            // SEC-18: perfis de login esquecidos também saem durante o uso,
            // não só no próximo boot ou login.
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(3600));
                yimusic_core::browser_login::cleanup_stale_profiles();
            });
            app.manage(web_player::WebPlayer::new());
            app.manage(player::Player::new(app.handle().clone()));
            web_player::WebPlayer::start_rotation(app.handle().clone());
            let main = create_main_window(app)?;
            if on_second_display() {
                move_to_second_display(&main);
            }
            youtube::identify(&main);
            if cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_MUTE").is_some() {
                let window = main.clone();
                std::thread::spawn(move || webview::set_muted(&window, true));
            }
            #[cfg(windows)]
            {
                app.manage(smtc::Controls::default());
                smtc::Controls::install(app.handle());
            }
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
                if !containment::SYNC_ENABLED {
                    return;
                }
                // SYN-5: falha (422, 5xx, rede) dobra a espera até 5 min, em
                // vez de reenviar o mesmo lote a cada 2 s.
                let mut wait = SYNC_LOOP_MIN;
                loop {
                    tokio::time::sleep(wait).await;
                    if bg_sync.is_dirty() && bg_sync.is_connected() {
                        match bg_sync.sync_now(&bg_sync_store).await {
                            Ok(out) => {
                                wait = SYNC_LOOP_MIN;
                                if !out.changed_keys.is_empty() {
                                    let _ = bg_sync_store.flush();
                                    // A UI pode estar com uma lista antiga;
                                    // sem este aviso, o próximo like podia
                                    // tombstonear uma curtida só remota.
                                    let _ = sync_handle.emit_to(
                                        MAIN_WINDOW,
                                        events::SYNC_CHANGED,
                                        out.changed_keys,
                                    );
                                }
                            }
                            Err(e) => {
                                wait = next_sync_wait(wait);
                                tracing::warn!(
                                    "sync em segundo plano falhou ({}); nova tentativa em {} s",
                                    e.message,
                                    wait.as_secs()
                                );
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
            app.state::<player::Player>().stop();
            app.state::<web_player::WebPlayer>().destroy(app);
            let downloads = app.state::<downloads::Downloads>();
            downloads.freeze_queue();
            downloads.stop_worker(app);
            if let Err(e) = store.flush() {
                tracing::warn!("falha ao gravar state.json no fechamento: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn sync_backoff_doubles_up_to_five_minutes() {
        assert_eq!(next_sync_wait(SYNC_LOOP_MIN), Duration::from_secs(4));
        assert_eq!(next_sync_wait(Duration::from_secs(200)), SYNC_LOOP_MAX);
        assert_eq!(next_sync_wait(SYNC_LOOP_MAX), SYNC_LOOP_MAX);
    }

    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn main_navigation_is_allowlisted() {
        assert!(is_main_app_url(&url("http://tauri.localhost/index.html")));
        assert!(is_main_app_url(&url("https://tauri.localhost/")));
        assert!(is_main_app_url(&url("tauri://localhost/index.html")));
        assert!(!is_main_app_url(&url("https://music.youtube.com/")));
        assert!(!is_main_app_url(&url("https://tauri.localhost.evil.com/")));
        assert!(!is_main_app_url(&url(
            "file:///C:/Windows/System32/calc.exe"
        )));
        #[cfg(debug_assertions)]
        {
            assert!(is_main_app_url(&url("http://localhost:1420/")));
            assert!(!is_main_app_url(&url("http://localhost:3000/")));
        }
        #[cfg(not(debug_assertions))]
        assert!(!is_main_app_url(&url("http://localhost:1420/")));
    }

    #[test]
    fn external_links_are_limited_to_web_schemes() {
        assert!(is_external_web(&url("https://example.com/a")));
        assert!(is_external_web(&url("http://example.com")));
        assert!(!is_external_web(&url("file:///C:/x")));
        assert!(!is_external_web(&url("javascript:alert(1)")));
    }

    #[test]
    fn main_shim_exposes_internals_without_unsafe_inline() {
        assert!(MAIN_SHIM.contains("__TAURI_INTERNALS__"));
        assert!(MAIN_SHIM.contains("__TAURI__"));
        assert!(MAIN_SHIM.contains("cssText"));
        assert!(!MAIN_SHIM.contains("unsafe-inline"));
    }
}
