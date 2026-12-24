use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use yimusic_audio::{Config, Engine, Event, Setting, Song, BANDS};
use yimusic_core::local::SharedLibrary;
use yimusic_types::{containment, events as shared_events, is_local_id, is_video_id, AppError};

use crate::downloads::Downloads;
use crate::state::AppState;
use crate::web_player::WebPlayer;
use crate::{main_only, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

pub mod events {
    pub const STATE: &str = "player:state";
    pub const SPECTRUM: &str = "player:spectrum";
    pub const MEDIA_ACTION: &str = "player:media-action";
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayerState {
    token: u64,
    video_id: String,
    playing: bool,
    current_time: f64,
    duration: f64,
    buffering: bool,
    ended: bool,
    error: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Advanced {
    token: u64,
    video_id: String,
}

pub struct Player {
    engine: Engine,
    now_playing: Mutex<String>,
}

fn limited(state: &AppState, command: &'static str) -> CmdResult<()> {
    if state.rate.allow(command) {
        Ok(())
    } else {
        Err(AppError::new(
            "rate_limited",
            "Muitas trocas seguidas. Aguarde um instante.",
        ))
    }
}

fn number(value: &Value) -> CmdResult<f64> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(AppError::invalid)
}

fn setting(kind: &str, value: &Value) -> CmdResult<Option<Setting>> {
    let on = || value.as_bool().ok_or_else(AppError::invalid);
    Ok(Some(match kind {
        "volume" => Setting::Volume(number(value)?),
        "eq" => {
            let list = value
                .as_array()
                .filter(|a| a.len() == BANDS)
                .ok_or_else(AppError::invalid)?;
            let mut gains = [0.0; BANDS];
            for (slot, v) in gains.iter_mut().zip(list) {
                *slot = number(v)?;
            }
            Setting::Eq(gains)
        }
        "preamp" => Setting::Preamp(number(value)?),
        "normalize" => Setting::Normalize(on()?),
        "compressor" => Setting::Compressor(on()?),
        "rate" => Setting::Rate(number(value)?),
        "keepPitch" => Setting::KeepPitch(on()?),
        "gapless" => Setting::Gapless(on()?),
        "crossfade" => Setting::Crossfade(number(value)?),
        "skipSilence" => Setting::SkipSilence(on()?),
        "visualizer" => Setting::Spectrum(on()?),
        _ => return Ok(None),
    }))
}

fn test_flag(name: &str) -> bool {
    cfg!(debug_assertions) && std::env::var_os(name).is_some()
}

impl Player {
    pub fn new(app: AppHandle) -> Self {
        let config = Config {
            muted: test_flag("YIMUSIC_TEST_MUTE"),
            null: test_flag("YIMUSIC_TEST_NO_AUDIO"),
        };
        let engine = Engine::new(config, move |event| Self::forward(&app, event));
        Self {
            engine,
            now_playing: Mutex::new(String::new()),
        }
    }

    fn forward(app: &AppHandle, event: Event) {
        let _ = match event {
            Event::State(s) => app.emit_to(
                MAIN_WINDOW,
                events::STATE,
                PlayerState {
                    token: s.token,
                    video_id: s.id,
                    playing: s.playing,
                    current_time: s.position,
                    duration: s.duration,
                    buffering: s.buffering,
                    ended: s.ended,
                    error: s.error,
                },
            ),
            Event::Advanced { token, id } => {
                app.state::<Self>().remember(&id);
                app.emit_to(
                    MAIN_WINDOW,
                    shared_events::PLAYER_ADVANCED,
                    Advanced {
                        token,
                        video_id: id,
                    },
                )
            }
            Event::Spectrum(bars) => app.emit_to(MAIN_WINDOW, events::SPECTRUM, bars),
            Event::Slept => app.emit_to(MAIN_WINDOW, shared_events::PLAYER_SLEPT, ()),
            Event::Measured { id, loudness } => {
                app.state::<SharedLibrary>().set_loudness(&id, loudness);
                Ok(())
            }
        };
    }

    fn remember(&self, id: &str) {
        *self.now_playing.lock().unwrap_or_else(|e| e.into_inner()) = id.to_owned();
    }

    pub fn now_playing(&self) -> String {
        self.now_playing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn relocate(&self, from: &std::path::Path, to: &std::path::Path) {
        self.engine.relocate(from, to);
    }

    pub fn stop(&self) {
        self.engine.stop();
        self.remember("");
    }

    fn song(
        library: &SharedLibrary,
        downloads: &Downloads,
        id: &str,
        token: u64,
        at: f64,
    ) -> CmdResult<Song> {
        if token == 0 {
            return Err(AppError::invalid());
        }
        let at = if at.is_finite() { at.max(0.0) } else { 0.0 };
        if is_video_id(id) {
            let (path, loudness) = downloads.saved(id).ok_or_else(AppError::invalid)?;
            return Ok(Song {
                token,
                id: id.to_owned(),
                path,
                at,
                gain: None,
                loudness,
            });
        }
        if !is_local_id(id) {
            return Err(AppError::invalid());
        }
        let entry = library
            .get(id)
            .ok_or_else(|| AppError::new("missing", "Esta música saiu da sua biblioteca."))?;
        Ok(Song {
            token,
            id: id.to_owned(),
            path: entry.path,
            at,
            gain: entry.gain,
            loudness: entry.loudness,
        })
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn player_load(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    library: State<'_, SharedLibrary>,
    player: State<'_, Player>,
    web: State<'_, WebPlayer>,
    downloads: State<'_, Downloads>,
    video_id: String,
    autoplay: bool,
    token: u64,
    at: f64,
) -> CmdResult<()> {
    main_only(&window)?;
    limited(&state, "player_load").inspect_err(|_| {
        player.stop();
        web.destroy(&app);
    })?;
    if is_video_id(&video_id) && downloads.saved(&video_id).is_none() {
        containment::youtube()?;
        player.stop();
        player.remember(&video_id);
        return web.load(&app, &video_id, autoplay, token, at).await;
    }
    let song = Player::song(&library, &downloads, &video_id, token, at);
    web.destroy(&app);
    let song = song.inspect_err(|_| player.stop())?;
    player.remember(&video_id);
    player.engine.load(song, autoplay);
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn player_preload(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    library: State<'_, SharedLibrary>,
    player: State<'_, Player>,
    web: State<'_, WebPlayer>,
    downloads: State<'_, Downloads>,
    video_id: String,
    token: u64,
) -> CmdResult<()> {
    main_only(&window)?;
    if video_id.is_empty() {
        web.destroy_warm(&app);
        player.engine.stage(None);
        return Ok(());
    }
    limited(&state, "player_preload")?;
    if is_video_id(&video_id) && downloads.saved(&video_id).is_none() {
        containment::youtube()?;
        player.engine.stage(None);
        return web.preload(&app, &video_id).await;
    }
    web.destroy_warm(&app);
    if web.is_active() {
        player.engine.stage(None);
        return Ok(());
    }
    let song = Player::song(&library, &downloads, &video_id, token, 0.0)?;
    player.engine.stage(Some(song));
    Ok(())
}

#[tauri::command]
pub fn player_cmd(
    app: AppHandle,
    window: WebviewWindow,
    player: State<'_, Player>,
    web: State<'_, WebPlayer>,
    kind: String,
    value: Value,
) -> CmdResult<()> {
    main_only(&window)?;
    let engine = &player.engine;
    if let Some(s) = setting(&kind, &value)? {
        engine.set(s);
        if WebPlayer::has_setting(&kind) {
            web.command(&app, &kind, &value)?;
        }
        return Ok(());
    }
    if matches!(kind.as_str(), "play" | "pause" | "seek") && web.is_active() {
        return web.command(&app, &kind, &value);
    }
    match kind.as_str() {
        "play" => engine.play(),
        "pause" => engine.pause(),
        "stop" => {
            player.stop();
            web.destroy(&app);
        }
        "seek" => engine.seek(number(&value)?),
        "blend" => engine.blend(value.as_str().unwrap_or("linear")),
        "device" => {
            let id = value.as_str().filter(|v| v.len() <= 512);
            engine.device(id.ok_or_else(AppError::invalid)?);
        }
        "sleep" => {
            let secs = value.as_f64().filter(|v| v.is_finite() && *v > 0.0);
            engine.sleep(secs.map(|s| Duration::from_secs_f64(s.min(86_400.0))));
        }
        _ => return Err(AppError::invalid()),
    }
    Ok(())
}

#[tauri::command]
pub async fn player_skip_ad(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    web: State<'_, WebPlayer>,
) -> CmdResult<()> {
    main_only(&window)?;
    limited(&state, "player_skip_ad")?;
    web.skip_ad(&app).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    id: String,
    name: String,
    is_default: bool,
}

#[tauri::command]
pub async fn player_devices(window: WebviewWindow) -> CmdResult<Vec<AudioDevice>> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(|| {
        yimusic_audio::devices()
            .into_iter()
            .map(|d| AudioDevice {
                id: d.id,
                name: d.name,
                is_default: d.is_default,
            })
            .collect()
    })
    .await
    .map_err(|e| AppError::new("player", e.to_string()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn settings_are_validated() {
        assert_eq!(
            setting("volume", &json!(0.5)).unwrap(),
            Some(Setting::Volume(0.5))
        );
        assert!(setting("eq", &json!([0, 0, 0, 0, 0])).is_err());
        assert!(setting("eq", &json!(vec![1; BANDS])).unwrap().is_some());
        assert!(setting("normalize", &json!("sim")).is_err());
        assert_eq!(setting("play", &Value::Null).unwrap(), None);
    }
}
