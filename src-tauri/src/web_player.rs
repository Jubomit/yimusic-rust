use std::collections::hash_map::DefaultHasher;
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
use yimusic_audio::BANDS;
use yimusic_core::paths;
use yimusic_player::{
    apply_rotated_cookies, command_js, is_player_url, is_rotating_cookie_name, is_video_id,
    parse_cookie_string, skip_js, PlayerState,
};
use yimusic_types::{events as shared_events, AppError};

use crate::player::events;
use crate::state::AppState;
use crate::{webview, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

const WATCH_URL: &str = "https://music.youtube.com/watch?v=";
pub(crate) const LABEL_PREFIX: &str = "player-";
const PLAYER_ARGS: &str =
    "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
    --disable-renderer-backgrounding \
    --disable-features=msWebOOUI,msPdfOOUI,HardwareMediaKeyHandling,MediaSessionService";
const REST_AFTER_S: f64 = 4.0;
const ROTATION_EVERY: Duration = Duration::from_secs(10);
const PRELOAD_DEBOUNCE: Duration = Duration::from_millis(750);

fn test_muted() -> bool {
    cfg!(debug_assertions) && std::env::var_os("YIMUSIC_TEST_MUTE").is_some()
}

#[derive(Clone, Serialize)]
struct Settings {
    eq: [f64; BANDS],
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
    at: f64,
}

#[derive(Clone, Copy, Deserialize)]
pub(crate) struct Point {
    x: f64,
    y: f64,
}

struct Inner {
    active: Option<String>,
    token: u64,
    at: f64,
    warm: Option<(String, String)>,
    next_label: u64,
    settings: Settings,
    autoplay: bool,
    cookie_sig: Option<u64>,
    seen_cookies: Vec<(String, String)>,
    load_gen: u64,
    resting: bool,
    now_playing: String,
    last_preload: Option<(String, Instant)>,
    visitor: Visitor,
}

#[derive(Default)]
struct Visitor {
    generation: u64,
    retried: Vec<String>,
    refused: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Recognition {
    Settled,
    Retry,
    Refused,
    Restored,
}

impl Visitor {
    fn observe(&mut self, label: &str, signed_in: bool, generation: u64) -> Recognition {
        if self.generation != generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        if signed_in {
            self.retried.clear();
            return if std::mem::take(&mut self.refused) {
                Recognition::Restored
            } else {
                Recognition::Settled
            };
        }
        if self.refused {
            return Recognition::Settled;
        }
        if self.retried.iter().any(|l| l == label) {
            self.refused = true;
            return Recognition::Refused;
        }
        self.retried.push(label.to_owned());
        Recognition::Retry
    }
}

pub struct WebPlayer {
    token: String,
    script: String,
    inner: Mutex<Inner>,
    cookie_lock: tauri::async_runtime::Mutex<()>,
    load_lock: tokio::sync::Mutex<()>,
}

pub(crate) fn sig(cookie: &str) -> u64 {
    let mut h = DefaultHasher::new();
    cookie.hash(&mut h);
    h.finish()
}

fn err(e: impl std::fmt::Display) -> AppError {
    AppError::new("player", e.to_string())
}

impl Inner {
    fn drop_stale_cookies(&mut self) {
        if self.active.is_none() && self.warm.is_none() {
            self.cookie_sig = None;
        }
    }
}

impl WebPlayer {
    pub fn new() -> Self {
        let token = webview::random_token();
        Self {
            script: yimusic_player::script(&token),
            token,
            inner: Mutex::new(Inner {
                active: None,
                token: 0,
                at: 0.0,
                warm: None,
                next_label: 0,
                settings: Settings {
                    eq: [0.0; BANDS],
                    preamp: 0.0,
                    volume: 0.8,
                    normalize: true,
                    rate: 1.0,
                    compressor: false,
                    visualizer: false,
                },
                autoplay: true,
                cookie_sig: None,
                seen_cookies: Vec::new(),
                load_gen: 0,
                resting: false,
                now_playing: String::new(),
                last_preload: None,
                visitor: Visitor::default(),
            }),
            cookie_lock: tauri::async_runtime::Mutex::new(()),
            load_lock: tokio::sync::Mutex::new(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn window(app: &AppHandle, label: Option<String>) -> Option<WebviewWindow> {
        label.and_then(|l| app.get_webview_window(&l))
    }

    pub fn is_active(&self) -> bool {
        !self.lock().now_playing.is_empty()
    }

    fn active_window(&self, app: &AppHandle) -> Option<WebviewWindow> {
        Self::window(app, self.lock().active.clone())
    }

    fn spawn_window(&self, app: &AppHandle) -> CmdResult<WebviewWindow> {
        yimusic_types::containment::youtube()?;
        let label = {
            let mut inner = self.lock();
            inner.next_label += 1;
            format!("{LABEL_PREFIX}{}", inner.next_label)
        };
        let show = cfg!(debug_assertions) && std::env::var_os("YIMUSIC_SHOW_PLAYER").is_some();
        let blank = Url::parse("about:blank").map_err(err)?;
        let saved_env = std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");
        if let Some(port) = std::env::var("YIMUSIC_PLAYER_DEBUG_PORT")
            .ok()
            .filter(|_| cfg!(debug_assertions))
        {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                format!("{PLAYER_ARGS} --remote-debugging-port={port}"),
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
            .additional_browser_args(PLAYER_ARGS)
            .user_agent(&webview::chrome_user_agent())
            .initialization_script(&self.script)
            .on_navigation(|url| {
                url.as_str() == "about:blank"
                    || is_player_url(url.scheme(), url.host_str().unwrap_or(""))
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
            if test_muted() {
                let _ = webview::set_muted(w, true);
            }
            native::on_process_failed(w, app);
        }
        built
    }

    fn navigate_active(&self, w: &WebviewWindow, url: Url) -> CmdResult<()> {
        native::rest(w, false);
        self.lock().resting = false;
        if let Err(e) = w.navigate(url) {
            self.forget_window(w.label());
            let _ = w.destroy();
            return Err(err(e));
        }
        Ok(())
    }

    pub(crate) fn handle_process_failed(&self, app: &AppHandle, label: &str) {
        let (now_playing, token) = {
            let inner = self.lock();
            (inner.now_playing.clone(), inner.token)
        };
        let was_active = self.forget_failed_window(label);
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.destroy();
        }
        if was_active {
            tracing::warn!("processo do WebView2 do player falhou ({label}); estado limpo");
            let state = PlayerState {
                video_id: now_playing,
                token,
                lost: true,
                error: "O processo de reprodução falhou. Tente retomar a faixa.".into(),
                ..Default::default()
            };
            let _ = app.emit_to(MAIN_WINDOW, events::STATE, state.sanitize());
        }
    }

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
        let pairs = parse_cookie_string(&cookie);
        let seen = pairs
            .iter()
            .filter(|(name, _)| is_rotating_cookie_name(name))
            .cloned()
            .collect();
        tauri::async_runtime::spawn_blocking(move || native::replace_cookies(&w2, &pairs))
            .await
            .map_err(err)?
            .map_err(err)?;
        let mut inner = self.lock();
        inner.cookie_sig = Some(want);
        inner.seen_cookies = seen;
        drop(inner);
        Ok(())
    }

    fn recognize(&self, app: &AppHandle, w: &WebviewWindow, signed_in: bool) -> bool {
        let session = app.state::<AppState>().ytm.session_cookie_with_generation();
        let Some((_, generation)) = session else {
            return true;
        };
        let seen = self
            .lock()
            .visitor
            .observe(w.label(), signed_in, generation);
        match seen {
            Recognition::Settled => true,
            Recognition::Retry => {
                tracing::warn!("player abriu sem a conta; reenviando a sessão");
                let (app, w) = (app.clone(), w.clone());
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = app.state::<Self>().reopen(&app, &w).await {
                        tracing::warn!("sessão do player não reenviada: {}", e.message);
                    }
                });
                false
            }
            Recognition::Refused | Recognition::Restored => {
                let ok = seen == Recognition::Restored;
                let _ = app.emit_to(MAIN_WINDOW, shared_events::PLAYER_ACCOUNT, ok);
                true
            }
        }
    }

    async fn reopen(&self, app: &AppHandle, w: &WebviewWindow) -> CmdResult<()> {
        let _load = self.load_lock.lock().await;
        self.lock().cookie_sig = None;
        self.sync_cookies(app, w).await?;
        let video_id = {
            let inner = self.lock();
            if inner.active.as_deref() == Some(w.label()) {
                Some(inner.now_playing.clone())
            } else {
                inner
                    .warm
                    .as_ref()
                    .filter(|(l, _)| l == w.label())
                    .map(|(_, id)| id.clone())
            }
        };
        let Some(video_id) = video_id.filter(|id| is_video_id(id)) else {
            return Ok(());
        };
        let url = Url::parse(&format!("{WATCH_URL}{video_id}")).map_err(err)?;
        w.navigate(url).map_err(err)
    }

    fn eval(&self, w: &WebviewWindow, cmd: &Value) {
        let _ = w.eval(command_js(&self.token, cmd));
    }

    pub fn destroy_warm(&self, app: &AppHandle) {
        let warm = {
            let mut inner = self.lock();
            let warm = inner.warm.take();
            inner.drop_stale_cookies();
            warm
        };
        if let Some(label) = warm.map(|(l, _)| l) {
            if let Some(w) = Self::window(app, Some(label)) {
                let _ = w.destroy();
            }
        }
    }

    pub fn forget_window(&self, label: &str) -> bool {
        let mut inner = self.lock();
        let was_active = inner.active.as_deref() == Some(label);
        if was_active {
            inner.active = None;
        }
        if inner.warm.as_ref().is_some_and(|(l, _)| l == label) {
            inner.warm = None;
        }
        inner.drop_stale_cookies();
        was_active
    }

    fn activate_payload(&self) -> Value {
        let inner = self.lock();
        let mut v = serde_json::to_value(&inner.settings).unwrap_or_default();
        v["autoplay"] = json!(inner.autoplay);
        v["at"] = json!(inner.at);
        v
    }

    pub async fn load(
        &self,
        app: &AppHandle,
        video_id: &str,
        autoplay: bool,
        token: u64,
        at: f64,
    ) -> CmdResult<()> {
        let _load = self.load_lock.lock().await;
        let gen = {
            let mut inner = self.lock();
            inner.load_gen += 1;
            inner.autoplay = autoplay;
            inner.token = token;
            inner.at = if at.is_finite() {
                at.clamp(0.0, 86_400.0)
            } else {
                0.0
            };
            inner.now_playing = video_id.to_owned();
            inner.load_gen
        };
        let warm = self.lock().warm.clone();
        if let Some((label, _)) = warm.filter(|(_, id)| id == video_id) {
            if let Some(promoted) = app.get_webview_window(&label) {
                let old = {
                    let mut inner = self.lock();
                    inner.warm = None;
                    inner.resting = false;
                    inner.active.replace(label)
                };
                if let Some(o) = Self::window(app, old) {
                    let _ = o.destroy();
                }
                let p2 = promoted.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    webview::set_muted(&p2, test_muted())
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
        let _load = self.load_lock.lock().await;
        if !is_video_id(video_id) {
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
        let prepared = self.prepare_warm(app, &w, video_id).await;
        if prepared.is_err() {
            self.forget_window(w.label());
            let _ = w.destroy();
        }
        prepared
    }

    async fn prepare_warm(
        &self,
        app: &AppHandle,
        w: &WebviewWindow,
        video_id: &str,
    ) -> CmdResult<()> {
        let w2 = w.clone();
        tauri::async_runtime::spawn_blocking(move || webview::set_muted(&w2, true))
            .await
            .map_err(err)?
            .map_err(err)?;
        self.sync_cookies(app, w).await?;
        if self.lock().warm.as_ref().map(|(l, _)| l.as_str()) != Some(w.label()) {
            let _ = w.destroy();
            return Ok(());
        }
        let url = Url::parse(&format!("{WATCH_URL}{video_id}")).map_err(err)?;
        w.navigate(url).map_err(err)
    }

    pub async fn skip_ad(&self, app: &AppHandle) -> CmdResult<()> {
        let Some(w) = self.active_window(app) else {
            return Ok(());
        };
        let js = skip_js(&self.token);
        tauri::async_runtime::spawn_blocking(move || {
            let raw = webview::execute_script(&w, &js)?;
            match serde_json::from_str::<Option<Point>>(&raw) {
                Ok(Some(at)) => native::click(&w, at),
                _ => Ok(()),
            }
        })
        .await
        .map_err(err)?
        .map_err(err)
    }

    pub fn has_setting(kind: &str) -> bool {
        matches!(
            kind,
            "volume" | "eq" | "preamp" | "normalize" | "rate" | "compressor" | "visualizer"
        )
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
            "seek" => {
                let at = value
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(AppError::invalid)?;
                self.lock().at = at.min(86_400.0);
                json!(at)
            }
            _ => sent.unwrap_or(Value::Null),
        };
        if let Some(w) = self.active_window(app) {
            self.eval(&w, &json!({ "type": kind, "value": value }));
        }
        Ok(())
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
        for label in labels {
            if let Some(w) = Self::window(app, Some(label)) {
                let _ = w.destroy();
            }
        }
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
        let live: Vec<(String, String)> = live
            .iter()
            .filter(|c| is_rotating_cookie_name(c.name()))
            .filter(|c| c.domain().is_some_and(is_youtube_cookie_domain))
            .map(|c| (c.name().to_owned(), c.value().to_owned()))
            .collect();
        let rotated = changed_cookies(&self.lock().seen_cookies, &live);
        if let Some(merged) = apply_rotated_cookies(&vault, &rotated) {
            let new_sig = sig(&merged);
            if !ytm.save_rotated_cookie(&vault, generation, merged) {
                return;
            }
            let mut inner = self.lock();
            if inner.cookie_sig == Some(sig(&vault)) {
                inner.cookie_sig = Some(new_sig);
            }
        }
        self.lock().seen_cookies = live;
    }

    pub fn start_rotation(app: AppHandle) {
        std::thread::spawn(move || loop {
            std::thread::sleep(ROTATION_EVERY);
            app.state::<AppState>().ytm.save_renewed_session();
            app.state::<WebPlayer>().persist_rotated(&app);
        });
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

fn changed_cookies(seen: &[(String, String)], live: &[(String, String)]) -> Vec<(String, String)> {
    live.iter()
        .filter(|pair| !seen.contains(pair))
        .cloned()
        .collect()
}

fn preload_debounced(last: Option<&(String, Instant)>, video_id: &str, now: Instant) -> bool {
    last.is_some_and(|(id, at)| {
        id == video_id && now.saturating_duration_since(*at) < PRELOAD_DEBOUNCE
    })
}

fn player_ipc_allowed(label: &str, rate_ok: bool) -> bool {
    label.starts_with(LABEL_PREFIX) && rate_ok
}

fn from_player(window: &WebviewWindow, state: &AppState, command: &'static str) -> bool {
    player_ipc_allowed(window.label(), state.rate.allow(command))
}

#[tauri::command]
pub fn player_ready(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    player: State<'_, WebPlayer>,
    signed_in: Option<bool>,
) -> Option<Value> {
    if !from_player(&window, &state, "player_ready") {
        return None;
    }
    let preloaded = player.role(window.label())?;
    let reopening = signed_in.is_some_and(|ok| !player.recognize(&app, &window, ok));
    let inner = player.lock();
    serde_json::to_value(Ready {
        settings: inner.settings.clone(),
        autoplay: !preloaded && !reopening && inner.autoplay,
        preloaded,
        at: if preloaded { 0.0 } else { inner.at },
    })
    .ok()
}

const MAX_STATE_BODY: usize = 4096;
const MAX_SPECTRUM_BODY: usize = 256;

fn state_from_body(body: &InvokeBody) -> Option<PlayerState> {
    match body {
        InvokeBody::Raw(bytes) if bytes.len() <= MAX_STATE_BODY => {
            serde_json::from_slice(bytes).ok()
        }
        InvokeBody::Json(value) => {
            let state = value.get("state").unwrap_or(value);
            if !json_within(state, MAX_STATE_BODY) {
                return None;
            }
            PlayerState::deserialize(state).ok()
        }
        _ => None,
    }
}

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

#[tauri::command]
pub fn player_state(
    app: AppHandle,
    window: WebviewWindow,
    app_state: State<'_, AppState>,
    player: State<'_, WebPlayer>,
    request: tauri::ipc::Request<'_>,
) {
    let Some(state) = state_from_body(request.body()) else {
        return;
    };
    if from_player(&window, &app_state, "player_state")
        && player.role(window.label()) == Some(false)
    {
        let mut state = state.sanitize();
        state.token = player.lock().token;
        if state.playing && !state.ad && state.current_time > REST_AFTER_S {
            let first = !std::mem::replace(&mut player.lock().resting, true);
            if first {
                native::rest(&window, true);
            }
        }
        let _ = app.emit_to(MAIN_WINDOW, events::STATE, state);
    }
}

#[tauri::command]
pub fn player_spectrum(
    app: AppHandle,
    window: WebviewWindow,
    app_state: State<'_, AppState>,
    player: State<'_, WebPlayer>,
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

#[cfg(windows)]
pub(crate) mod native {
    use tauri::{AppHandle, Manager, WebviewWindow};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, ICoreWebView2_2, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, ProcessFailedEventHandler};
    use windows::core::{Interface, HSTRING};
    use yimusic_player::is_http_only_cookie_name;

    use crate::webview;

    pub fn replace_cookies(w: &WebviewWindow, pairs: &[(String, String)]) -> Result<(), String> {
        let pairs = pairs.to_vec();
        // SAFETY: chamadas COM na thread da janela, com objetos do próprio WebView.
        webview::on_webview(w, move |pw| unsafe {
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

    pub fn rest(w: &WebviewWindow, resting: bool) {
        // SAFETY: chamadas COM na thread da janela, com objetos do próprio WebView.
        let result = w.with_webview(move |pw| {
            let run = || unsafe {
                let controller = pw.controller();
                controller.SetIsVisible(!resting)?;
                let core: ICoreWebView2_19 = controller.CoreWebView2()?.cast()?;
                core.SetMemoryUsageTargetLevel(if resting {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                })
            };
            let done: windows::core::Result<()> = run();
            if let Err(e) = done {
                tracing::warn!("economia de memória do player: {e}");
            }
        });
        if let Err(e) = result {
            tracing::warn!("economia de memória do player: {e}");
        }
    }

    pub fn click(w: &WebviewWindow, at: super::Point) -> Result<(), String> {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let pressed = kind != "mouseMoved";
            let params = serde_json::json!({
                "type": kind, "x": at.x, "y": at.y,
                "button": if pressed { "left" } else { "none" },
                "clickCount": i32::from(pressed),
            })
            .to_string();
            // SAFETY: chamadas COM na thread da janela, com objetos do próprio WebView.
            webview::on_webview(w, move |pw| unsafe {
                let core = pw.controller().CoreWebView2()?;
                let done =
                    CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                core.CallDevToolsProtocolMethod(
                    &HSTRING::from("Input.dispatchMouseEvent"),
                    &HSTRING::from(params),
                    &done,
                )
            })?;
        }
        Ok(())
    }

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

    pub fn on_process_failed(w: &WebviewWindow, app: &AppHandle) {
        let label = w.label().to_owned();
        let app = app.clone();
        // SAFETY: chamadas COM na thread da janela, com objetos do próprio WebView.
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
                    app2.state::<super::WebPlayer>()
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

    pub fn rest(_: &WebviewWindow, _: bool) {}

    pub fn click(_: &WebviewWindow, _: super::Point) -> Result<(), String> {
        Err("player só no Windows".into())
    }

    pub fn replace_cookies(_: &WebviewWindow, _: &[(String, String)]) -> Result<(), String> {
        Err("player só no Windows".into())
    }
}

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
    fn destroyed_window_forgets_labels() {
        let p = WebPlayer::new();
        p.lock().active = Some("player-1".into());
        p.lock().warm = Some(("player-2".into(), "dQw4w9WgXcQ".into()));
        p.forget_window("player-2");
        assert!(p.lock().warm.is_none());
        assert_eq!(p.lock().active.as_deref(), Some("player-1"));
        p.forget_window("player-1");
        assert!(p.lock().active.is_none());
    }

    #[test]
    fn only_cookies_the_player_renewed_go_to_the_vault() {
        let pair = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        let seen = [pair("SIDCC", "a"), pair("__Secure-1PSIDTS", "a")];
        assert!(changed_cookies(&seen, &seen).is_empty());
        let live = [pair("SIDCC", "b"), pair("__Secure-1PSIDTS", "a")];
        assert_eq!(changed_cookies(&seen, &live), [pair("SIDCC", "b")]);
    }

    #[test]
    fn last_window_takes_the_cookies_with_it() {
        let p = WebPlayer::new();
        p.lock().active = Some("player-1".into());
        p.lock().warm = Some(("player-2".into(), "dQw4w9WgXcQ".into()));
        p.lock().cookie_sig = Some(42);
        p.forget_window("player-2");
        assert_eq!(p.lock().cookie_sig, Some(42));
        p.forget_window("player-1");
        assert!(p.lock().cookie_sig.is_none());
    }

    #[test]
    fn visitor_page_retries_once_per_window_and_warns_once_per_session() {
        let mut v = Visitor::default();
        assert_eq!(v.observe("player-1", true, 1), Recognition::Settled);
        assert_eq!(v.observe("player-1", false, 1), Recognition::Retry);
        assert_eq!(v.observe("player-2", false, 1), Recognition::Retry);
        assert_eq!(v.observe("player-1", false, 1), Recognition::Refused);
        assert_eq!(v.observe("player-2", false, 1), Recognition::Settled);
        assert_eq!(v.observe("player-3", false, 1), Recognition::Settled);
        assert_eq!(v.observe("player-3", true, 1), Recognition::Restored);
        assert_eq!(v.observe("player-3", false, 1), Recognition::Retry);
        assert_eq!(v.observe("player-3", false, 2), Recognition::Retry);
    }

    #[test]
    fn failed_window_forces_cookie_resync() {
        let p = WebPlayer::new();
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
    fn only_player_windows_use_ipc() {
        assert!(player_ipc_allowed("player-1", true));
        assert!(!player_ipc_allowed("player-1", false));
        assert!(!player_ipc_allowed("main", true));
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
    }
}
