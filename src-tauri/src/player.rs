use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::ipc::InvokeBody;
use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use yimusic_core::paths;
use yimusic_player::{
    apply_rotated_cookies, command_js, is_player_url, is_rotating_cookie_name, is_video_id,
    parse_cookie_string, PlayerState,
};
use yimusic_types::AppError;

use crate::state::AppState;
use crate::{main_only, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

const WATCH_URL: &str = "https://music.youtube.com/watch?v=";
pub(crate) const LABEL_PREFIX: &str = "player-";
pub(crate) const BROWSER_ARGS: &str =
    "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
    --disable-renderer-backgrounding --disable-features=msWebOOUI,msPdfOOUI";
const ROTATION_EVERY: Duration = Duration::from_secs(30);
const PRELOAD_DEBOUNCE: Duration = Duration::from_millis(750);

fn is_offline_player_url(url: &Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("yimusic-media.localhost")
        && url.path() == "/player"
}

pub(crate) fn test_muted() -> bool {
    cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_MUTE").is_some()
}

pub mod events {
    pub const STATE: &str = "player:state";
    pub const SPECTRUM: &str = "player:spectrum";
    pub const MEDIA_ACTION: &str = "player:media-action";
}

#[derive(Clone, Serialize)]
struct Settings {
    eq: [f64; 5],
    preamp: f64,
    volume: f64,
    normalize: bool,
    rate: f64,
    compressor: bool,
    visualizer: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ready {
    #[serde(flatten)]
    settings: Settings,
    autoplay: bool,
    preloaded: bool,
}

struct Inner {
    active: Option<String>,
    warm: Option<(String, String)>,
    next_label: u64,
    settings: Settings,
    autoplay: bool,
    cookie_sig: Option<u64>,
    load_gen: u64,
    now_playing: String,
    last_preload: Option<(String, Instant)>,
}

pub struct Player {
    token: String,
    script: String,
    inner: Mutex<Inner>,
    media_tokens: Mutex<HashMap<String, String>>,
    cookie_lock: tauri::async_runtime::Mutex<()>,
    /// Serializa ciclos de carga; duas chamadas concorrentes não podem criar
    /// duas janelas `player-*` e deixar uma órfã.
    load_lock: tokio::sync::Mutex<()>,
}

/// PLAYER-A9: o token do canal `window.__yimusic_<token>` vem do CSPRNG do
/// sistema; o `RandomState` (PID + relógio) fica só como último recurso.
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_ok() {
        return bytes.iter().map(|b| format!("{b:02x}")).collect();
    }
    fallback_token()
}

fn fallback_token() -> String {
    use std::hash::BuildHasher;
    let (a, b) = (
        std::collections::hash_map::RandomState::new(),
        std::collections::hash_map::RandomState::new(),
    );
    format!(
        "{:016x}{:016x}",
        a.hash_one(std::process::id()),
        b.hash_one(std::time::SystemTime::now())
    )
}

/// Token de mídia por janela: 128 bits do CSPRNG do sistema, em hexadecimal.
pub(crate) fn random_media_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_err() {
        return fallback_token();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sig(cookie: &str) -> u64 {
    let mut h = DefaultHasher::new();
    cookie.hash(&mut h);
    h.finish()
}

fn err(e: impl std::fmt::Display) -> AppError {
    AppError::new("player", e.to_string())
}

pub(crate) fn chrome_user_agent() -> String {
    let major = tauri::webview_version()
        .ok()
        .and_then(|v| v.split('.').next().map(str::to_owned))
        .unwrap_or_else(|| "133".into());
    format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
}

impl Player {
    pub fn new() -> Self {
        let token = random_token();
        Self {
            script: yimusic_player::script(&token),
            token,
            inner: Mutex::new(Inner {
                active: None,
                warm: None,
                next_label: 0,
                settings: Settings {
                    eq: [0.0; 5],
                    preamp: 0.0,
                    volume: 0.8,
                    normalize: true,
                    rate: 1.0,
                    compressor: false,
                    visualizer: false,
                },
                autoplay: true,
                cookie_sig: None,
                load_gen: 0,
                now_playing: String::new(),
                last_preload: None,
            }),
            media_tokens: Mutex::new(HashMap::new()),
            cookie_lock: tauri::async_runtime::Mutex::new(()),
            load_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Token autorizado a pedir `/player`, `/audio` e (somente na janela main)
    /// `/cover` pelo protocolo `yimusic-media`.
    pub(crate) fn media_token(&self, label: &str) -> Option<String> {
        self.media_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(label)
            .cloned()
    }

    pub(crate) fn offline_url(&self, label: &str, id: &str) -> Option<Url> {
        let token = self.media_token(label)?;
        Url::parse(&format!(
            "{}/player?v={id}&t={token}",
            yimusic_core::downloads::MEDIA_ORIGIN
        ))
        .ok()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn window(app: &AppHandle, label: Option<String>) -> Option<WebviewWindow> {
        label.and_then(|l| app.get_webview_window(&l))
    }

    fn active_window(&self, app: &AppHandle) -> Option<WebviewWindow> {
        Self::window(app, self.lock().active.clone())
    }

    fn spawn_window(&self, app: &AppHandle) -> CmdResult<WebviewWindow> {
        let label = {
            let mut inner = self.lock();
            inner.next_label += 1;
            format!("{LABEL_PREFIX}{}", inner.next_label)
        };
        let media_token = random_media_token();
        let show = cfg!(debug_assertions) && std::env::var_os("YIMUSIC_SHOW_PLAYER").is_some();
        let blank = Url::parse("about:blank").map_err(err)?;
        let saved_env = std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");
        if let Some(port) = std::env::var("YIMUSIC_PLAYER_DEBUG_PORT")
            .ok()
            .filter(|_| cfg!(debug_assertions))
        {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                format!("{BROWSER_ARGS} --remote-debugging-port={port}"),
            );
        }
        let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
            .title("YiMusic — Player")
            .inner_size(1100.0, 720.0)
            .visible(show)
            .skip_taskbar(!show)
            .focused(false)
            .data_directory(paths::local_dir().join("webview-player"))
            .incognito(true)
            .additional_browser_args(BROWSER_ARGS)
            .user_agent(&chrome_user_agent())
            .initialization_script(&self.script)
            .on_navigation(|url| {
                url.as_str() == "about:blank"
                    || is_player_url(url.scheme(), url.host_str().unwrap_or(""))
                    || is_offline_player_url(url)
            })
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_download(|_, _| false)
            .build()
            .map_err(err);
        if cfg!(debug_assertions) && std::env::var_os("YIMUSIC_PLAYER_DEBUG_PORT").is_some() {
            match saved_env {
                Some(v) => std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", v),
                None => std::env::remove_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"),
            }
        }
        if let Ok(w) = &built {
            self.media_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(label.clone(), media_token);
            if test_muted() {
                let _ = native::set_muted(w, true);
            }
            native::on_process_failed(w, app);
        }
        built
    }

    /// Navegação que falha deixa o WebView inutilizável; sem limpar, o rótulo
    /// ativo seguiria apontando para ele e as próximas faixas também falhariam.
    fn navigate_active(&self, w: &WebviewWindow, url: Url) -> CmdResult<()> {
        if let Err(e) = w.navigate(url) {
            self.forget_window(w.label());
            let _ = w.destroy();
            return Err(err(e));
        }
        Ok(())
    }

    /// O processo do WebView2 caiu (renderer/GPU/browser). A janela continua
    /// existindo, mas morta, então não chega `WindowEvent::Destroyed`: limpa o
    /// estado, destrói a janela e, se era a ativa, avisa a UI com um erro para
    /// a próxima reprodução abrir um player novo.
    pub(crate) fn handle_process_failed(&self, app: &AppHandle, label: &str) {
        let now_playing = self.lock().now_playing.clone();
        let was_active = self.forget_failed_window(label);
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.destroy();
        }
        if was_active {
            tracing::warn!("processo do WebView2 do player falhou ({label}); estado limpo");
            let state = PlayerState {
                video_id: now_playing,
                error: "O processo de reprodução falhou. Tente retomar a faixa.".into(),
                ..Default::default()
            };
            let _ = app.emit_to(MAIN_WINDOW, events::STATE, state.sanitize());
        }
    }

    /// Como `forget_window`, e também zera a assinatura dos cookies: a janela
    /// é InPrivate e os cookies morrem com o processo. Sem isso o próximo
    /// `sync_cookies` acharia que nada mudou e o player novo abriria sem a
    /// sessão.
    fn forget_failed_window(&self, label: &str) -> bool {
        let was_active = self.forget_window(label);
        self.lock().cookie_sig = None;
        was_active
    }

    async fn sync_cookies(&self, app: &AppHandle, w: &WebviewWindow) -> CmdResult<()> {
        let _guard = self.cookie_lock.lock().await;
        let cookie = app
            .state::<AppState>()
            .ytm
            .session_cookie()
            .unwrap_or_default();
        let want = sig(&cookie);
        if self.lock().cookie_sig == Some(want) {
            return Ok(());
        }
        self.lock().cookie_sig = None;
        let w2 = w.clone();
        tauri::async_runtime::spawn_blocking(move || {
            native::replace_cookies(&w2, &parse_cookie_string(&cookie))
        })
        .await
        .map_err(err)?
        .map_err(err)?;
        self.lock().cookie_sig = Some(want);
        Ok(())
    }

    fn eval(&self, w: &WebviewWindow, cmd: &Value) {
        let _ = w.eval(command_js(&self.token, cmd));
    }

    fn destroy_warm(&self, app: &AppHandle) {
        let warm = self.lock().warm.take();
        if let Some(label) = warm.map(|(l, _)| l) {
            self.media_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&label);
            if let Some(w) = Self::window(app, Some(label)) {
                let _ = w.destroy();
            }
        }
    }

    /// PLAYER-A10: janela `player-*` destruída por fora (WebView2 caiu,
    /// processo filho morreu) não passa por `destroy`/`destroy_warm`; sem isto
    /// o token de mídia e o rótulo ativo/aquecido ficavam órfãos.
    /// Devolve `true` se a janela esquecida era a ativa.
    pub fn forget_window(&self, label: &str) -> bool {
        self.media_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(label);
        let mut inner = self.lock();
        let was_active = inner.active.as_deref() == Some(label);
        if was_active {
            inner.active = None;
        }
        if inner.warm.as_ref().is_some_and(|(l, _)| l == label) {
            inner.warm = None;
        }
        was_active
    }

    fn activate_payload(&self) -> Value {
        let inner = self.lock();
        let mut v = serde_json::to_value(&inner.settings).unwrap_or_default();
        v["autoplay"] = json!(inner.autoplay);
        v
    }

    pub async fn load(&self, app: &AppHandle, video_id: &str, autoplay: bool) -> CmdResult<()> {
        let _load = self.load_lock.lock().await;
        let gen = {
            let mut inner = self.lock();
            inner.load_gen += 1;
            inner.autoplay = autoplay;
            inner.now_playing = video_id.to_owned();
            inner.load_gen
        };
        if app
            .state::<crate::downloads::Downloads>()
            .is_offline(video_id)
        {
            self.destroy_warm(app);
            let w = match self.active_window(app) {
                Some(w) => w,
                None => {
                    let w = self.spawn_window(app)?;
                    if self.lock().load_gen != gen {
                        let _ = w.destroy();
                        return Ok(());
                    }
                    self.lock().active = Some(w.label().to_owned());
                    w
                }
            };
            let local = self
                .offline_url(w.label(), video_id)
                .ok_or_else(|| err("token de mídia indisponível para a página offline"))?;
            return self.navigate_active(&w, local);
        }
        let warm = self.lock().warm.clone();
        if let Some((label, _)) = warm.filter(|(_, id)| id == video_id) {
            if let Some(promoted) = app.get_webview_window(&label) {
                let old = {
                    let mut inner = self.lock();
                    inner.warm = None;
                    inner.active.replace(label)
                };
                if let Some(o) = Self::window(app, old) {
                    let _ = o.destroy();
                }
                let p2 = promoted.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    native::set_muted(&p2, test_muted())
                })
                .await;
                let payload = json!({ "type": "activate", "value": self.activate_payload() });
                self.eval(&promoted, &payload);
                return Ok(());
            }
        }
        self.destroy_warm(app);
        let w = match self.active_window(app) {
            Some(w) => w,
            None => {
                let w = self.spawn_window(app)?;
                if self.lock().load_gen != gen {
                    let _ = w.destroy();
                    return Ok(());
                }
                self.lock().active = Some(w.label().to_owned());
                w
            }
        };
        self.sync_cookies(app, &w).await?;
        if self.lock().load_gen != gen {
            return Ok(());
        }
        let url = Url::parse(&format!("{WATCH_URL}{video_id}")).map_err(err)?;
        self.navigate_active(&w, url)
    }

    pub async fn preload(&self, app: &AppHandle, video_id: &str) -> CmdResult<()> {
        if !is_video_id(video_id)
            || app
                .state::<crate::downloads::Downloads>()
                .is_offline(video_id)
        {
            self.destroy_warm(app);
            return Ok(());
        }
        let now = Instant::now();
        {
            let mut inner = self.lock();
            if inner.warm.as_ref().is_some_and(|(_, id)| id == video_id)
                || preload_debounced(inner.last_preload.as_ref(), video_id, now)
            {
                return Ok(());
            }
            inner.last_preload = Some((video_id.to_owned(), now));
        }
        self.destroy_warm(app);
        let w = self.spawn_window(app)?;
        self.lock().warm = Some((w.label().to_owned(), video_id.to_owned()));
        let w2 = w.clone();
        tauri::async_runtime::spawn_blocking(move || native::set_muted(&w2, true))
            .await
            .map_err(err)?
            .map_err(err)?;
        self.sync_cookies(app, &w).await?;
        if self.lock().warm.as_ref().map(|(l, _)| l.as_str()) != Some(w.label()) {
            let _ = w.destroy();
            return Ok(());
        }
        let url = Url::parse(&format!("{WATCH_URL}{video_id}")).map_err(err)?;
        w.navigate(url).map_err(err)
    }

    pub fn command(&self, app: &AppHandle, kind: &str, value: &Value) -> CmdResult<()> {
        let sent = {
            let mut inner = self.lock();
            let s = &mut inner.settings;
            match kind {
                "play" | "pause" | "seek" => None,
                "volume" => {
                    s.volume = value.as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
                    Some(json!(s.volume))
                }
                "eq" => {
                    let arr = value.as_array().ok_or_else(AppError::invalid)?;
                    for (i, g) in s.eq.iter_mut().enumerate() {
                        *g = arr
                            .get(i)
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0)
                            .clamp(-12.0, 12.0);
                    }
                    Some(json!(s.eq))
                }
                "preamp" => {
                    s.preamp = value.as_f64().unwrap_or(0.0).clamp(-12.0, 12.0);
                    Some(json!(s.preamp))
                }
                "normalize" => {
                    s.normalize = value.as_bool() == Some(true);
                    Some(json!(s.normalize))
                }
                "rate" => {
                    s.rate = value
                        .as_f64()
                        .filter(|v| v.is_finite())
                        .unwrap_or(1.0)
                        .clamp(0.5, 2.0);
                    Some(json!(s.rate))
                }
                "compressor" => {
                    s.compressor = value.as_bool() == Some(true);
                    Some(json!(s.compressor))
                }
                "visualizer" => {
                    s.visualizer = value.as_bool() == Some(true);
                    Some(json!(s.visualizer))
                }
                _ => return Err(AppError::invalid()),
            }
        };
        let value = match kind {
            "play" => {
                self.lock().autoplay = true;
                Value::Null
            }
            "pause" => {
                self.lock().autoplay = false;
                Value::Null
            }
            "seek" => json!(value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(AppError::invalid)?),
            _ => sent.unwrap_or(Value::Null),
        };
        if let Some(w) = self.active_window(app) {
            self.eval(&w, &json!({ "type": kind, "value": value }));
        }
        Ok(())
    }

    pub fn destroy_all(app: &AppHandle) {
        app.state::<Player>().destroy(app);
    }

    pub fn session_changed(app: &AppHandle) {
        Self::destroy_all(app);
    }

    pub fn destroy(&self, app: &AppHandle) {
        let (active, warm) = {
            let mut inner = self.lock();
            inner.load_gen += 1;
            inner.cookie_sig = None;
            inner.now_playing.clear();
            (inner.active.take(), inner.warm.take())
        };
        let labels: Vec<String> = [active, warm.map(|(l, _)| l)]
            .into_iter()
            .flatten()
            .collect();
        {
            let mut tokens = self.media_tokens.lock().unwrap_or_else(|e| e.into_inner());
            for label in &labels {
                tokens.remove(label);
            }
        }
        for label in labels {
            if let Some(w) = Self::window(app, Some(label)) {
                let _ = w.destroy();
            }
        }
    }

    /// Chamado quando o cofre trava: o áudio para e a página remota/link
    /// offline deixa de existir, sem continuar enviando comandos atrás do PIN.
    pub fn suspend(app: &AppHandle) {
        let player = app.state::<Player>();
        if let Some(w) = player.active_window(app) {
            let _ = w.eval(command_js(&player.token, &json!({ "type": "pause" })));
        }
        player.destroy(app);
    }

    fn persist_rotated(&self, app: &AppHandle) {
        let Some(w) = self.active_window(app) else {
            return;
        };
        let ytm = &app.state::<AppState>().ytm;
        let Some((vault, generation)) = ytm.session_cookie_with_generation() else {
            return;
        };
        let Ok(url) = Url::parse("https://music.youtube.com") else {
            return;
        };
        let Ok(live) = w.cookies_for_url(url) else {
            return;
        };
        let rotated: Vec<(String, String)> = live
            .iter()
            .filter(|c| is_rotating_cookie_name(c.name()))
            .filter(|c| c.domain().is_some_and(is_youtube_cookie_domain))
            .map(|c| (c.name().to_owned(), c.value().to_owned()))
            .collect();
        if let Some(merged) = apply_rotated_cookies(&vault, &rotated) {
            let new_sig = sig(&merged);
            if ytm.save_rotated_cookie(&vault, generation, merged) {
                self.lock().cookie_sig = Some(new_sig);
            }
        }
    }

    pub fn start_rotation(app: AppHandle) {
        std::thread::spawn(move || loop {
            std::thread::sleep(ROTATION_EVERY);
            app.state::<Player>().persist_rotated(&app);
        });
    }

    pub fn now_playing(&self) -> String {
        self.lock().now_playing.clone()
    }

    fn role(&self, label: &str) -> Option<bool> {
        let inner = self.lock();
        if inner.active.as_deref() == Some(label) {
            Some(false)
        } else if inner.warm.as_ref().is_some_and(|(l, _)| l == label) {
            Some(true)
        } else {
            None
        }
    }
}

fn ensure_player_unlocked(locked: bool) -> CmdResult<()> {
    if locked {
        Err(crate::auth::locked_error())
    } else {
        Ok(())
    }
}

fn preload_debounced(last: Option<&(String, Instant)>, video_id: &str, now: Instant) -> bool {
    last.is_some_and(|(id, at)| {
        id == video_id && now.saturating_duration_since(*at) < PRELOAD_DEBOUNCE
    })
}

#[tauri::command]
pub async fn player_load(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    player: State<'_, Player>,
    video_id: String,
    autoplay: Option<bool>,
) -> CmdResult<()> {
    main_only(&window)?;
    crate::auth::ensure_unlocked(&state)?;
    if !state.rate.allow("player_load") {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    if !is_video_id(&video_id) {
        return Err(AppError::invalid());
    }
    player.load(&app, &video_id, autoplay != Some(false)).await
}

#[tauri::command]
pub async fn player_preload(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    player: State<'_, Player>,
    video_id: String,
) -> CmdResult<()> {
    main_only(&window)?;
    crate::auth::ensure_unlocked(&state)?;
    if !state.rate.allow("player_preload") {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    player.preload(&app, &video_id).await
}

#[tauri::command]
pub fn player_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    player: State<'_, Player>,
    kind: String,
    value: Option<Value>,
) -> CmdResult<()> {
    main_only(&window)?;
    ensure_player_unlocked(state.lock().is_locked())?;
    player.command(&app, &kind, &value.unwrap_or(Value::Null))
}

fn player_ipc_allowed(label: &str, locked: bool, rate_ok: bool) -> bool {
    label.starts_with(LABEL_PREFIX) && !locked && rate_ok
}

fn from_player(window: &WebviewWindow, state: &AppState, command: &'static str) -> bool {
    player_ipc_allowed(
        window.label(),
        state.lock().is_locked(),
        state.rate.allow(command),
    )
}

#[tauri::command]
pub fn player_ready(
    window: WebviewWindow,
    state: State<'_, AppState>,
    player: State<'_, Player>,
) -> Option<Value> {
    if !from_player(&window, &state, "player_ready") {
        return None;
    }
    let preloaded = player.role(window.label())?;
    let inner = player.lock();
    serde_json::to_value(Ready {
        settings: inner.settings.clone(),
        autoplay: !preloaded && inner.autoplay,
        preloaded,
    })
    .ok()
}

const MAX_STATE_BODY: usize = 4096;
const MAX_SPECTRUM_BODY: usize = 256;
const MAX_ACTION_BODY: usize = 32;

fn state_from_body(body: &InvokeBody) -> Option<PlayerState> {
    match body {
        InvokeBody::Raw(bytes) if bytes.len() <= MAX_STATE_BODY => {
            serde_json::from_slice(bytes).ok()
        }
        InvokeBody::Json(value) => {
            let state = value.get("state").unwrap_or(value);
            // PLAYER-A5: mede escrevendo num contador que para no limite, sem
            // montar a string inteira; desserializa por referência, sem clone.
            if !json_within(state, MAX_STATE_BODY) {
                return None;
            }
            PlayerState::deserialize(state).ok()
        }
        _ => None,
    }
}

/// `true` se a serialização de `v` cabe em `max` bytes. Para de escrever assim
/// que passa do limite.
fn json_within(v: &Value, max: usize) -> bool {
    struct Limit {
        written: usize,
        max: usize,
    }
    impl std::io::Write for Limit {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written += buf.len();
            if self.written > self.max {
                return Err(std::io::Error::other("limite"));
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(&mut Limit { written: 0, max }, v).is_ok()
}

fn spectrum_from_body(body: &InvokeBody) -> Option<Vec<u8>> {
    match body {
        InvokeBody::Raw(bytes) if bytes.len() <= MAX_SPECTRUM_BODY => Some(bytes.clone()),
        InvokeBody::Json(value) => {
            let list = value
                .as_array()
                .or_else(|| value.get("data").and_then(Value::as_array))?;
            if list.len() > MAX_SPECTRUM_BODY {
                return None;
            }
            list.iter()
                .map(|v| v.as_u64().filter(|n| *n <= 255).map(|n| n as u8))
                .collect()
        }
        _ => None,
    }
}

fn action_from_body(body: &InvokeBody) -> Option<String> {
    match body {
        InvokeBody::Raw(bytes) if bytes.len() <= MAX_ACTION_BODY => {
            std::str::from_utf8(bytes).ok().map(str::to_owned)
        }
        InvokeBody::Json(value) => value
            .as_str()
            .or_else(|| value.get("action").and_then(Value::as_str))
            .filter(|s| s.len() <= MAX_ACTION_BODY)
            .map(str::to_owned),
        _ => None,
    }
}

#[tauri::command]
pub fn player_state(
    app: AppHandle,
    window: WebviewWindow,
    app_state: State<'_, AppState>,
    player: State<'_, Player>,
    request: tauri::ipc::Request<'_>,
) {
    let Some(state) = state_from_body(request.body()) else {
        return;
    };
    if from_player(&window, &app_state, "player_state")
        && player.role(window.label()) == Some(false)
    {
        let _ = app.emit_to(MAIN_WINDOW, events::STATE, state.sanitize());
    }
}

#[tauri::command]
pub fn player_spectrum(
    app: AppHandle,
    window: WebviewWindow,
    app_state: State<'_, AppState>,
    player: State<'_, Player>,
    request: tauri::ipc::Request<'_>,
) {
    let Some(data) = spectrum_from_body(request.body()) else {
        return;
    };
    if from_player(&window, &app_state, "player_spectrum")
        && player.role(window.label()) == Some(false)
    {
        let _ = app.emit_to(MAIN_WINDOW, events::SPECTRUM, data);
    }
}

#[tauri::command]
pub fn player_media_action(
    app: AppHandle,
    window: WebviewWindow,
    app_state: State<'_, AppState>,
    player: State<'_, Player>,
    request: tauri::ipc::Request<'_>,
) {
    let Some(action) = action_from_body(request.body()) else {
        return;
    };
    let known = matches!(action.as_str(), "play" | "pause" | "next" | "previous");
    if known
        && from_player(&window, &app_state, "player_media_action")
        && player.role(window.label()) == Some(false)
    {
        let _ = app.emit_to(MAIN_WINDOW, events::MEDIA_ACTION, action);
    }
}

#[cfg(windows)]
pub(crate) mod native {
    use std::sync::mpsc;
    use std::time::Duration;

    use tauri::{AppHandle, Manager, WebviewWindow};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_2, ICoreWebView2_8, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    use webview2_com::{ExecuteScriptCompletedHandler, ProcessFailedEventHandler};
    use windows::core::{Interface, HSTRING};
    use yimusic_player::is_http_only_cookie_name;

    fn on_webview<T: Send + 'static>(
        w: &WebviewWindow,
        f: impl FnOnce(&tauri::webview::PlatformWebview) -> windows::core::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        w.with_webview(move |pw| {
            let _ = tx.send(f(&pw).map_err(|e| e.to_string()));
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(|e| e.to_string())?
    }

    pub fn replace_cookies(w: &WebviewWindow, pairs: &[(String, String)]) -> Result<(), String> {
        let pairs = pairs.to_vec();
        on_webview(w, move |pw| unsafe {
            let core: ICoreWebView2_2 = pw.controller().CoreWebView2()?.cast()?;
            let mgr = core.CookieManager()?;
            mgr.DeleteAllCookies()?;
            for (name, value) in &pairs {
                let domain = if name.starts_with("__Host-") {
                    "music.youtube.com"
                } else {
                    ".youtube.com"
                };
                let c = mgr.CreateCookie(
                    &HSTRING::from(name),
                    &HSTRING::from(value),
                    &HSTRING::from(domain),
                    &HSTRING::from("/"),
                )?;
                c.SetIsSecure(true)?;
                c.SetSameSite(COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE)?;
                c.SetIsHttpOnly(is_http_only_cookie_name(name))?;
                mgr.AddOrUpdateCookie(&c)?;
            }
            Ok(())
        })
    }

    pub fn execute_script(w: &WebviewWindow, js: &str) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        let js = js.to_owned();
        w.with_webview(move |pw| {
            let run = || unsafe {
                let core = pw.controller().CoreWebView2()?;
                let tx2 = tx.clone();
                let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, json| {
                    let _ = tx2.send(hr.map(|_| json).map_err(|e| e.to_string()));
                    Ok(())
                }));
                core.ExecuteScript(&HSTRING::from(js), &handler)
            };
            if let Err(e) = run() {
                let _ = tx.send(Err(e.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?
    }

    pub fn set_muted(w: &WebviewWindow, muted: bool) -> Result<(), String> {
        on_webview(w, move |pw| unsafe {
            let core: ICoreWebView2_8 = pw.controller().CoreWebView2()?.cast()?;
            core.SetIsMuted(muted)
        })
    }

    /// GPU, utilitários e iframes o WebView2 recria sozinho; só derruba o
    /// player quando o browser ou o renderer da página morreu ou travou. Tipo
    /// desconhecido (args ausentes) conta como fatal, como antes.
    pub(crate) fn is_fatal_process_failure(kind: Option<COREWEBVIEW2_PROCESS_FAILED_KIND>) -> bool {
        kind.is_none_or(|k| {
            matches!(
                k,
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            )
        })
    }

    /// Registra `ProcessFailed`. O evento chega na thread da UI de dentro do
    /// próprio WebView2; a limpeza (que destrói a janela) vai para depois via
    /// `run_on_main_thread` para não destruir o WebView dentro do callback.
    pub fn on_process_failed(w: &WebviewWindow, app: &AppHandle) {
        let label = w.label().to_owned();
        let app = app.clone();
        let _ = w.with_webview(move |pw| unsafe {
            let Ok(core) = pw.controller().CoreWebView2() else {
                return;
            };
            let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let kind = args.and_then(|a| {
                    let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    a.ProcessFailedKind(&mut k).ok().map(|()| k)
                });
                if !is_fatal_process_failure(kind) {
                    return Ok(());
                }
                let (app2, label2) = (app.clone(), label.clone());
                let _ = app.run_on_main_thread(move || {
                    app2.state::<super::Player>()
                        .handle_process_failed(&app2, &label2);
                });
                Ok(())
            }));
            let mut token = 0i64;
            let _ = core.add_ProcessFailed(&handler, &mut token);
        });
    }
}

#[cfg(not(windows))]
pub(crate) mod native {
    use tauri::{AppHandle, WebviewWindow};

    pub fn on_process_failed(_: &WebviewWindow, _: &AppHandle) {}

    pub fn replace_cookies(_: &WebviewWindow, _: &[(String, String)]) -> Result<(), String> {
        Err("player só no Windows".into())
    }

    pub fn set_muted(_: &WebviewWindow, _: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn execute_script(_: &WebviewWindow, _: &str) -> Result<String, String> {
        Err("downloads só no Windows".into())
    }
}

/// Host exato `youtube.com` ou subdomínio; `ends_with("youtube.com")` aceitaria
/// `notyoutube.com`.
fn is_youtube_cookie_domain(domain: &str) -> bool {
    let host = domain.trim_start_matches('.').to_ascii_lowercase();
    host == "youtube.com" || host.ends_with(".youtube.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_cookie_domain_rejects_lookalikes() {
        assert!(is_youtube_cookie_domain("youtube.com"));
        assert!(is_youtube_cookie_domain(".youtube.com"));
        assert!(is_youtube_cookie_domain("music.youtube.com"));
        assert!(is_youtube_cookie_domain(".Music.YouTube.com"));
        assert!(!is_youtube_cookie_domain("notyoutube.com"));
        assert!(!is_youtube_cookie_domain("evil-youtube.com"));
        assert!(!is_youtube_cookie_domain("youtube.com.evil.net"));
    }

    #[cfg(windows)]
    #[test]
    fn only_browser_and_renderer_failures_destroy_the_player() {
        use super::native::is_fatal_process_failure as fatal;
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        assert!(fatal(None));
        assert!(fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
        )));
        assert!(fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
        )));
        assert!(fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
        )));
        assert!(!fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED
        )));
        assert!(!fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED
        )));
        assert!(!fatal(Some(
            COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED
        )));
    }

    fn state_body() -> Vec<u8> {
        serde_json::to_vec(&PlayerState {
            video_id: "dQw4w9WgXcQ".into(),
            playing: true,
            ..PlayerState::default()
        })
        .unwrap()
    }

    #[test]
    fn destroyed_window_forgets_token_and_labels() {
        let p = Player::new();
        p.media_tokens.lock().unwrap().extend([
            ("player-1".into(), "t1".into()),
            ("player-2".into(), "t2".into()),
        ]);
        p.lock().active = Some("player-1".into());
        p.lock().warm = Some(("player-2".into(), "dQw4w9WgXcQ".into()));
        p.forget_window("player-2");
        assert!(p.lock().warm.is_none());
        assert_eq!(p.lock().active.as_deref(), Some("player-1"));
        assert!(!p.media_tokens.lock().unwrap().contains_key("player-2"));
        p.forget_window("player-1");
        assert!(p.lock().active.is_none());
        assert!(p.media_tokens.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_window_forces_cookie_resync() {
        let p = Player::new();
        p.lock().active = Some("player-1".into());
        p.lock().cookie_sig = Some(42);
        assert!(p.forget_failed_window("player-1"));
        assert!(p.lock().active.is_none());
        assert!(p.lock().cookie_sig.is_none());
        p.lock().cookie_sig = Some(42);
        assert!(!p.forget_failed_window("player-9"));
        assert!(p.lock().cookie_sig.is_none());
    }

    #[test]
    fn locked_player_rejects_commands_and_ipc() {
        assert!(ensure_player_unlocked(false).is_ok());
        assert_eq!(ensure_player_unlocked(true).unwrap_err().code, "locked");
        assert!(player_ipc_allowed("player-1", false, true));
        assert!(!player_ipc_allowed("player-1", true, true));
        assert!(!player_ipc_allowed("main", false, true));
    }

    #[test]
    fn media_tokens_are_opaque_and_unique() {
        let a = random_media_token();
        let b = random_media_token();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn preload_is_debounced_per_video() {
        let now = Instant::now();
        let last = ("dQw4w9WgXcQ".to_owned(), now);
        assert!(preload_debounced(Some(&last), "dQw4w9WgXcQ", now));
        assert!(!preload_debounced(Some(&last), "9bZkp7q19f0", now));
        assert!(!preload_debounced(
            Some(&last),
            "dQw4w9WgXcQ",
            now + PRELOAD_DEBOUNCE
        ));
        assert!(!preload_debounced(None, "dQw4w9WgXcQ", now));
    }

    #[test]
    fn json_size_check_stops_at_limit() {
        let small = serde_json::json!({ "videoId": "dQw4w9WgXcQ" });
        assert!(json_within(&small, 64));
        let big = serde_json::json!({ "x": "a".repeat(10_000) });
        assert!(!json_within(&big, 1024));
        assert!(json_within(&big, 20_000));
    }

    #[test]
    fn raw_bodies_are_size_checked() {
        let body = InvokeBody::Raw(state_body());
        assert_eq!(
            state_from_body(&body).map(|s| s.video_id),
            Some("dQw4w9WgXcQ".into())
        );
        let huge = InvokeBody::Raw(vec![b' '; MAX_STATE_BODY + 1]);
        assert!(state_from_body(&huge).is_none());

        let spectrum = InvokeBody::Raw(vec![1u8; MAX_SPECTRUM_BODY]);
        assert_eq!(
            spectrum_from_body(&spectrum).map(|b| b.len()),
            Some(MAX_SPECTRUM_BODY)
        );
        assert!(spectrum_from_body(&InvokeBody::Raw(vec![0u8; MAX_SPECTRUM_BODY + 1])).is_none());

        assert_eq!(
            action_from_body(&InvokeBody::Raw(b"next".to_vec())).as_deref(),
            Some("next")
        );
        assert!(action_from_body(&InvokeBody::Raw(vec![b'x'; MAX_ACTION_BODY + 1])).is_none());
    }

    #[test]
    fn legacy_json_bodies_stay_compatible() {
        let state = json!({ "state": { "videoId": "dQw4w9WgXcQ", "playing": false } });
        assert_eq!(
            state_from_body(&InvokeBody::Json(state)).map(|s| s.video_id),
            Some("dQw4w9WgXcQ".into())
        );
        let spectrum = json!({ "data": [1, 2, 255] });
        assert_eq!(
            spectrum_from_body(&InvokeBody::Json(spectrum)),
            Some(vec![1, 2, 255])
        );
        assert_eq!(
            spectrum_from_body(&InvokeBody::Json(json!([3, 4]))),
            Some(vec![3, 4])
        );
        let action = json!({ "action": "pause" });
        assert_eq!(
            action_from_body(&InvokeBody::Json(action)).as_deref(),
            Some("pause")
        );
        assert_eq!(
            action_from_body(&InvokeBody::Json(json!("next"))).as_deref(),
            Some("next")
        );
        assert!(action_from_body(&InvokeBody::Json(json!({ "action": "x".repeat(33) }))).is_none());
    }
}
