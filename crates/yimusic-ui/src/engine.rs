use std::collections::HashSet;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use yimusic_types::{store_keys, RelatedData, StoreSetArgs, Track};

use crate::bridge;
use crate::state::{format_time, Player, QueueResult, Repeat};
use crate::toast::{Kind, RESUME_DURATION};

const MAX_SAVED_QUEUE: usize = 100;

#[derive(Default)]
pub struct Refs {
    pending_seek: Option<f64>,
    needs_reload: bool,
    media_error_id: String,
    page_ready: bool,
    ended: bool,
    last_cmd: f64,
    playing_since: f64,
    unavailable_skips: u32,
    played: HashSet<String>,
    preloaded_id: String,
    last_played: Option<(String, f64)>,
    restored: Option<(String, f64)>,
    /// Id do aviso "Continuar de onde parou" na tela: o próximo substitui o
    /// anterior em vez de empilhar.
    resume_toast: Option<u32>,
    /// PLAYER-A8: última sessão gravada; igual à nova, não grava (sem fsync
    /// a cada 5 s com o player pausado).
    last_session: Option<Value>,
    radio_busy: bool,
    /// PLAYER-A4: "próxima" clicada enquanto o rádio busca faixas; é aplicada
    /// quando a busca termina, em vez de ser descartada.
    pending_next: bool,
    /// A busca do rádio em andamento é a continuação automática do fim da
    /// fila (e não um "Iniciar rádio" a partir de uma faixa).
    radio_auto: bool,
    prefs: Map<String, Value>,
    pub(crate) last_eq_send: f64,
    pub(crate) last_eq_gains: [f64; 5],
    pub(crate) last_eq_preamp: f64,
    pub(crate) eq_sent: bool,
    pub(crate) eq_pending: bool,
    pub(crate) eq_timer: bool,
    last_volume_send: f64,
    volume_pending: bool,
    volume_timer: bool,
    /// UI-25-07: geração do salvamento adiado das preferências de volume.
    volume_save_gen: u64,
}

fn now() -> f64 {
    js_sys::Date::now()
}

const VOLUME_SAVE_DEBOUNCE_MS: i32 = 500;

pub(crate) fn cmd(kind: &'static str, value: Value) {
    spawn_forever(async move {
        let _ =
            bridge::invoke::<_, ()>("player_cmd", &json!({ "kind": kind, "value": value })).await;
    });
}

fn store_set(key: &'static str, value: Value) {
    spawn_forever(async move {
        let _ = bridge::invoke::<_, ()>(
            "store_set",
            &StoreSetArgs {
                key: key.into(),
                value,
            },
        )
        .await;
    });
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct EngineState {
    video_id: String,
    playing: bool,
    current_time: f64,
    duration: f64,
    buffering: bool,
    ad: bool,
    ended: bool,
    unavailable: bool,
    error: String,
}

/// PLAYER-A2: a sessão guarda `set_video_ids`/`copies` (identidade da
/// ocorrência na playlist) e o `setVideoId` da faixa atual, para restaurar a
/// ocorrência exata e "remover" mirar a linha certa.
fn session_snapshot(queue: &[Track], index: usize, time: f64) -> Value {
    let index = index.min(queue.len().saturating_sub(1));
    let start = index
        .saturating_sub(MAX_SAVED_QUEUE / 2)
        .min(queue.len().saturating_sub(MAX_SAVED_QUEUE));
    let slice: Vec<Value> = queue[start..(start + MAX_SAVED_QUEUE).min(queue.len())]
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "title": t.title, "artist": t.artist, "artists": t.artists, "album": t.album,
                "duration": t.duration, "cover": t.cover, "color": t.color, "secondary_color": t.secondary_color,
                "kind": t.kind, "set_video_ids": t.set_video_ids, "copies": t.copies,
            })
        })
        .collect();
    let current = queue.get(index);
    json!({
        "queue": slice,
        "index": index - start,
        "currentId": current.map(|t| t.id.as_str()),
        "currentSetVideoId": current.and_then(|t| t.set_video_ids.first()),
        "time": time.floor(),
    })
}

/// PLAYER-A2 (review #22): com faixa repetida, a ocorrência certa é a de mesmo
/// `set_video_ids`; só sem ela vale a primeira com o mesmo id.
fn occurrence_index(queue: &[Track], track: &Track) -> Option<usize> {
    queue
        .iter()
        .position(|t| t.id == track.id && t.set_video_ids == track.set_video_ids)
        .or_else(|| queue.iter().position(|t| t.id == track.id))
}

/// Mensagem do erro de mídia com o motivo do player (curto, sem quebra).
fn media_error_message(detail: &str) -> String {
    let reason: String = detail
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect();
    if reason.is_empty() {
        "Erro ao tocar esta faixa.".to_owned()
    } else {
        format!("Erro ao tocar esta faixa ({reason}).")
    }
}

fn media_action_allowed(has_track: bool, has_queue: bool) -> bool {
    has_track && has_queue
}

fn parse_session(v: &Value) -> Option<(Vec<Track>, usize, f64)> {
    let queue: Vec<Track> = v
        .get("queue")?
        .as_array()?
        .iter()
        .filter_map(|t| serde_json::from_value::<Track>(t.clone()).ok())
        .filter(|t| {
            t.id.len() == 11
                && t.id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .map(|mut t| {
            if t.title.is_empty() {
                t.title = "Sem título".into();
            }
            if t.artist.is_empty() {
                t.artist = "Artista desconhecido".into();
            }
            t
        })
        .take(MAX_SAVED_QUEUE)
        .collect();
    if queue.is_empty() {
        return None;
    }
    let mut index = v
        .get("index")
        .and_then(Value::as_u64)
        .map_or(0, |i| i as usize);
    if index >= queue.len() {
        index = 0;
    }
    if let Some(id) = v
        .get(if v.get("currentId").is_some() {
            "currentId"
        } else {
            "current_id"
        })
        .and_then(Value::as_str)
    {
        let svid = v.get("currentSetVideoId").and_then(Value::as_str);
        let same =
            |t: &Track| t.id == id && svid.is_none_or(|s| t.set_video_ids.iter().any(|x| x == s));
        if !same(&queue[index]) {
            if let Some(found) = queue
                .iter()
                .position(same)
                .or_else(|| queue.iter().position(|t| t.id == id))
            {
                index = found;
            }
        }
    }
    let dur = queue[index].duration;
    let time = v
        .get("time")
        .and_then(Value::as_f64)
        .filter(|t| t.is_finite() && *t > 0.0 && !(dur > 0.0 && *t >= dur))
        .unwrap_or(0.0);
    Some((queue, index, time))
}

impl Player {
    pub(crate) fn refs(&self) -> impl std::ops::DerefMut<Target = Refs> {
        self.refs.write_unchecked()
    }

    fn set_time(&mut self, t: f64) {
        if (*self.current_time.peek() - t).abs() > f64::EPSILON {
            self.current_time.set(t);
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        if let Some(Value::Object(p)) = state.get(store_keys::PREFS) {
            let b = |k: &str| p.get(k).and_then(Value::as_bool);
            if let Some(v) = p
                .get("volume")
                .and_then(Value::as_f64)
                .filter(|v| (0.0..=1.0).contains(v))
            {
                self.volume.set(v);
            }
            if let Some(v) = b("muted") {
                self.muted.set(v);
            }
            match p.get("repeat").and_then(Value::as_str) {
                Some("off") => self.repeat.set(Repeat::Off),
                Some("one") => self.repeat.set(Repeat::One),
                Some("all") => self.repeat.set(Repeat::All),
                _ => {}
            }
            if let Some(v) = b("shuffle") {
                self.shuffle.set(v);
            }
            if let Some(v) = b("autoRadio") {
                self.auto_radio.set(v);
            }
            if let Some(v) = b("normalize") {
                self.normalize.set(v);
            }
            if let Some(v) = p
                .get("rate")
                .and_then(Value::as_f64)
                .filter(|v| (0.5..=2.0).contains(v))
            {
                self.rate.set(v);
            }
            if let Some(v) = b("compressor") {
                self.compressor.set(v);
            }
            if let Some(v) = b("historyEnabled") {
                self.history_enabled.set(v);
            }
            if let Some(v) = b("coverSpin") {
                self.cover_spin.set(v);
            }
            self.eq.set(crate::eq::EqState::from_prefs(p));
            self.refs().prefs = p.clone();
        }
        if let Some((queue, index, time)) = state.get(store_keys::SESSION).and_then(parse_session) {
            let track = queue[index].clone();
            self.duration.set(track.duration);
            self.current_time.set(time);
            self.refs().restored = Some((track.id.clone(), time));
            self.current.set(track);
            self.queue.set(queue);
            self.index.set(index);
        }
        self.send_audio_settings();
    }

    fn send_audio_settings(&self) {
        self.send_volume();
        cmd("normalize", json!(*self.normalize.peek()));
        cmd("rate", json!(*self.rate.peek()));
        cmd("compressor", json!(*self.compressor.peek()));
        self.send_eq();
    }

    pub fn set_normalize(&mut self, on: bool) {
        self.normalize.set(on);
        cmd("normalize", json!(on));
        self.save_prefs();
    }

    pub fn set_compressor(&mut self, on: bool) {
        self.compressor.set(on);
        cmd("compressor", json!(on));
        self.save_prefs();
    }

    pub fn set_auto_radio(&mut self, on: bool) {
        self.auto_radio.set(on);
        self.save_prefs();
    }

    pub fn set_history_enabled(&mut self, on: bool) {
        self.history_enabled.set(on);
        self.save_prefs();
    }

    pub fn reset_playback(&mut self) {
        cmd("pause", Value::Null);
        self.playing.set(false);
        self.queue.set(Vec::new());
        self.index.set(0);
        self.current.set(Track::empty());
        self.current_time.set(0.0);
        self.duration.set(0.0);
        let (prefs, volume_save_gen) = {
            let r = self.refs.peek();
            (r.prefs.clone(), r.volume_save_gen)
        };
        // A geração do salvamento de volume sobrevive ao reset: um timer
        // pendente continua casando só com o próprio ajuste.
        *self.refs() = Refs {
            prefs,
            volume_save_gen,
            ..Refs::default()
        };
        self.show_lyrics.set(false);
        self.show_visualizer.set(false);
        self.show_equalizer.set(false);
        self.show_queue.set(false);
        self.show_now_playing.set(false);
        if *self.mini.peek() {
            crate::components::miniplayer::set_mini(*self, false);
        }
        self.sleep_timer.set(None);
        self.lyrics.set(crate::lyrics::LyricsState::default());
        self.lyric_offsets.set(Vec::new());
    }

    pub(crate) fn clear_played(&self) {
        self.refs().played.clear();
    }

    pub(crate) fn pause_now(&mut self) {
        cmd("pause", Value::Null);
        self.refs().last_cmd = now();
        self.playing.set(false);
    }

    fn send_volume(&self) {
        let v = if *self.muted.peek() {
            0.0
        } else {
            *self.volume.peek()
        };
        cmd("volume", json!(v * v));
        let mut r = self.refs();
        r.last_volume_send = now();
        r.volume_pending = false;
    }

    /// Volume do slider: atualiza a UI na hora e manda no máximo 10 IPC/s.
    pub fn preview_volume(&mut self, v: f64) {
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume.set(v);
        if v > 0.0 && *self.muted.peek() {
            self.muted.set(false);
        }
        self.send_volume_throttled();
    }

    /// Fim do gesto (`onchange`): entrega o valor final e persiste uma vez.
    pub fn commit_volume(&mut self) {
        self.send_volume();
        self.save_prefs();
    }

    fn send_volume_throttled(&self) {
        if now() - self.refs.peek().last_volume_send >= 100.0 {
            self.send_volume();
            return;
        }
        {
            let mut r = self.refs();
            r.volume_pending = true;
            if r.volume_timer {
                return;
            }
            r.volume_timer = true;
        }
        let this = *self;
        spawn_forever(async move {
            crate::dom::sleep_ms(100).await;
            let pending = {
                let mut r = this.refs();
                r.volume_timer = false;
                std::mem::take(&mut r.volume_pending)
            };
            if pending {
                this.send_volume();
            }
        });
    }

    pub fn save_prefs(&self) {
        let repeat = match *self.repeat.peek() {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        };
        let mut p = self.refs.peek().prefs.clone();
        p.insert("volume".into(), json!(*self.volume.peek()));
        p.insert("muted".into(), json!(*self.muted.peek()));
        p.insert("repeat".into(), json!(repeat));
        p.insert("shuffle".into(), json!(*self.shuffle.peek()));
        p.insert("autoRadio".into(), json!(*self.auto_radio.peek()));
        p.insert("normalize".into(), json!(*self.normalize.peek()));
        p.insert("rate".into(), json!(*self.rate.peek()));
        p.insert("compressor".into(), json!(*self.compressor.peek()));
        p.insert("historyEnabled".into(), json!(*self.history_enabled.peek()));
        self.eq.peek().write_prefs(&mut p);
        p.insert("lyricsFontSize".into(), json!(*self.lyrics_font.peek()));
        p.insert("coverSpin".into(), json!(*self.cover_spin.peek()));
        self.refs().prefs = p.clone();
        store_set(store_keys::PREFS, Value::Object(p));
    }

    pub fn save_session(&self) {
        if !*self.account_ok.peek() {
            return;
        }
        let queue = self.queue.peek();
        if queue.is_empty() {
            return;
        }
        let index = *self.index.peek();
        let time = self
            .refs
            .peek()
            .restored
            .as_ref()
            .map_or(*self.current_time.peek(), |r| r.1);
        let snapshot = session_snapshot(&queue, index, time);
        drop(queue);
        if self.refs.peek().last_session.as_ref() == Some(&snapshot) {
            return;
        }
        self.refs().last_session = Some(snapshot.clone());
        store_set(store_keys::SESSION, snapshot);
    }

    pub fn install(self) {
        spawn_forever(async move {
            let _ = bridge::listen_forever("player:state", move |s: EngineState| {
                let mut p = self;
                p.on_state(s);
            })
            .await;
        });
        spawn_forever(async move {
            let _ = bridge::listen_raw("player:spectrum", move |payload| {
                if !*self.show_visualizer.peek() {
                    return;
                }
                if let Ok(d) = serde_wasm_bindgen::from_value::<Vec<u8>>(payload) {
                    let mut s = self.spectrum;
                    s.set(d);
                }
            })
            .await;
        });
        spawn_forever(async move {
            let _ = bridge::listen_forever("player:media-action", move |a: String| {
                let mut p = self;
                p.on_media_action(&a);
            })
            .await;
        });
        spawn_forever(async move {
            loop {
                crate::dom::sleep_ms(5000).await;
                self.save_session();
            }
        });
    }

    fn load_in_player(&self, id: String, title: String, autoplay: bool) {
        {
            let mut r = self.refs();
            r.page_ready = false;
            r.ended = false;
        }
        let mut this = *self;
        spawn_forever(async move {
            let res = bridge::invoke::<_, ()>(
                "player_load",
                &json!({ "videoId": id, "autoplay": autoplay }),
            )
            .await;
            if this.current.peek().id != id {
                return;
            }
            match res {
                Ok(()) => this.refs().page_ready = true,
                Err(e) => {
                    tracing_warn(&format!(
                        "Falha ao reproduzir \"{title}\" ({id}): {}",
                        e.message
                    ));
                    {
                        let mut r = this.refs();
                        r.page_ready = true;
                        r.pending_seek = None;
                        r.needs_reload = true;
                    }
                    cmd("pause", Value::Null);
                    this.playing.set(false);
                    this.toasts.show(
                        "Não foi possível carregar a faixa. Toque em Play para tentar de novo.",
                        Kind::Error,
                    );
                }
            }
        });
    }

    fn track_finished(&self) -> bool {
        let d = *self.duration.peek();
        self.refs.peek().ended || (d > 0.0 && *self.current_time.peek() >= d - 0.5)
    }

    fn on_state(&mut self, s: EngineState) {
        let track_id = self.current.peek().id.clone();
        if !s.video_id.is_empty() && s.video_id != track_id {
            return;
        }
        if *self.is_ad.peek() != s.ad {
            self.is_ad.set(s.ad);
        }
        if *self.buffering.peek() != s.buffering {
            self.buffering.set(s.buffering);
        }
        if !s.error.is_empty() {
            {
                let mut r = self.refs();
                r.needs_reload = true;
                r.playing_since = 0.0;
                if r.media_error_id == track_id {
                    return;
                }
                r.media_error_id = track_id.clone();
            }
            if s.unavailable {
                self.playing.set(false);
                self.skip_unavailable();
                return;
            }
            let at = self.current_time.peek().max(s.current_time);
            if s.duration > 0.0 && at >= s.duration - 15.0 {
                self.handle_ended();
                return;
            }
            self.playing.set(false);
            // IDEIAS-A10: o erro traz o motivo e uma ação de tentar de novo,
            // em vez de só um aviso de 3 s.
            let mut p = *self;
            self.toasts.show_action(
                media_error_message(&s.error),
                Kind::Error,
                "Tentar de novo",
                move || {
                    p.refs().last_cmd = now();
                    p.reload_at_current_time();
                    p.playing.set(true);
                },
            );
            return;
        }
        if s.playing {
            let mut r = self.refs();
            r.media_error_id.clear();
            r.unavailable_skips = 0;
            r.needs_reload = false;
        }
        if s.ad {
            return;
        }
        let (pending, ready) = {
            let r = self.refs.peek();
            (r.pending_seek, r.page_ready)
        };
        if pending.is_some() && !ready {
            return;
        }
        if let (Some(t), true) = (pending, s.duration > 0.0) {
            self.refs().pending_seek = None;
            if t < s.duration - 1.0 {
                cmd("seek", json!(t));
                self.set_time(t);
                return;
            }
        }
        if s.duration > 0.0 && (*self.duration.peek() - s.duration).abs() > f64::EPSILON {
            self.duration.set(s.duration);
        }
        self.set_time(s.current_time);
        let next = self.next_preload_id();
        let left = s.duration - s.current_time;
        if s.playing
            && s.duration > 6.0
            && left <= 22.0
            && left > 1.2
            && !next.is_empty()
            && self.refs.peek().preloaded_id != next
        {
            self.refs().preloaded_id = next.clone();
            preload(next);
        }
        let t = now();
        let settled = self.refs.peek().restored.is_none() && t - self.refs.peek().last_cmd > 2000.0;
        {
            let mut r = self.refs();
            if !s.playing {
                r.playing_since = 0.0;
            } else if r.playing_since == 0.0 {
                r.playing_since = t;
            }
        }
        let playing = *self.playing.peek();
        if s.playing
            && !playing
            && settled
            && s.current_time > 0.5
            && t - self.refs.peek().playing_since > 700.0
        {
            self.playing.set(true);
        }
        if !s.playing && !s.ended && !s.buffering && s.current_time > 0.5 && playing && settled {
            self.playing.set(false);
        }
        if s.ended {
            self.refs().ended = true;
            self.handle_ended();
        }
    }

    fn next_preload_id(&self) -> String {
        let queue = self.queue.peek();
        let current = self.current.peek();
        if !*self.account_ok.peek()
            || *self.shuffle.peek()
            || *self.repeat.peek() == Repeat::One
            || queue.len() <= 1
            || current.id.is_empty()
        {
            return String::new();
        }
        let i = *self.index.peek();
        let next = if i + 1 < queue.len() {
            Some(i + 1)
        } else if *self.repeat.peek() == Repeat::All {
            Some(0)
        } else {
            None
        };
        next.and_then(|n| queue.get(n))
            .filter(|t| t.id != current.id)
            .map(|t| t.id.clone())
            .unwrap_or_default()
    }

    pub fn check_preload(&self) {
        let pre = self.refs.peek().preloaded_id.clone();
        if !pre.is_empty() && pre != self.next_preload_id() {
            let promoted = pre == self.current.peek().id;
            self.refs().preloaded_id.clear();
            if !promoted {
                preload(String::new());
            }
        }
    }

    fn start_track(&mut self) {
        let track = self.current.peek().clone();
        self.refs().last_cmd = now();
        if !*self.account_ok.peek() || track.id.is_empty() {
            cmd("pause", Value::Null);
            self.playing.set(false);
            return;
        }
        {
            let mut r = self.refs();
            if let Some((id, _)) = &r.restored {
                if *id == track.id {
                    return;
                }
                r.restored = None;
            }
            r.pending_seek = None;
            r.needs_reload = false;
        }
        self.set_time(0.0);
        self.duration.set(track.duration);
        let left = self.refs().last_played.take();
        if *self.history_enabled.peek() {
            let resume_at = self.data.resume_position(&track.id);
            self.data.record_play(&track, left);
            if resume_at > 0.0 {
                let mut this = *self;
                if let Some(previous) = self.refs().resume_toast.take() {
                    self.toasts.dismiss(previous);
                }
                let id = self.toasts.show_action_for(
                    RESUME_DURATION,
                    format!(
                        "Continuar \"{}\" de onde parou ({})?",
                        track.title,
                        format_time(resume_at)
                    ),
                    Kind::Info,
                    "Continuar",
                    move || this.seek_to(resume_at),
                );
                self.refs().resume_toast = Some(id);
            }
        }
        if self.refs.peek().preloaded_id == track.id {
            self.refs().preloaded_id.clear();
        }
        self.check_preload();
        self.load_in_player(track.id, track.title, *self.playing.peek());
    }

    fn go_to(&mut self, idx: usize) {
        let Some(track) = self.queue.peek().get(idx).cloned() else {
            return;
        };
        self.index.set(idx);
        let old = self.current.peek().clone();
        if old.id == track.id {
            return;
        }
        if !old.id.is_empty() {
            self.refs().last_played = Some((old.id.clone(), *self.current_time.peek()));
        }
        self.current.set(track);
        self.start_track();
        self.save_session();
    }

    fn resume_restored(&mut self) {
        let Some((id, time)) = self.refs().restored.take() else {
            return;
        };
        {
            let mut r = self.refs();
            r.last_cmd = now();
            r.needs_reload = false;
            r.pending_seek = (time > 1.0).then_some(time);
        }
        self.set_time(time);
        self.playing.set(true);
        let title = self.current.peek().title.clone();
        self.load_in_player(id, title, true);
    }

    pub fn is_restored_current(&self) -> bool {
        self.refs
            .peek()
            .restored
            .as_ref()
            .is_some_and(|(id, _)| *id == self.current.peek().id)
    }

    pub fn toggle_play(&mut self) {
        if !*self.account_ok.peek() {
            self.playing.set(false);
            cmd("pause", Value::Null);
            return;
        }
        if self.current.peek().id.is_empty() {
            return;
        }
        self.refs().last_cmd = now();
        if self.is_restored_current() {
            self.resume_restored();
            return;
        }
        if *self.playing.peek() {
            cmd("pause", Value::Null);
            self.playing.set(false);
        } else if self.refs.peek().needs_reload {
            self.reload_at_current_time();
        } else if self.track_finished() {
            self.restart_current();
        } else {
            cmd("play", Value::Null);
            self.playing.set(true);
        }
    }

    pub fn play_track(&mut self, track: &Track, queue: &[Track]) {
        if !*self.account_ok.peek() {
            self.playing.set(false);
            self.toasts
                .show("Conecte sua conta para tocar músicas.", Kind::Info);
            return;
        }
        if track.id.is_empty() {
            return;
        }
        self.direction.set(1);
        if track.id == self.current.peek().id {
            self.refs().last_cmd = now();
            if self.is_restored_current() {
                self.resume_restored();
            } else if self.refs.peek().needs_reload {
                self.reload_at_current_time();
            } else if self.track_finished() {
                self.restart_current();
            } else {
                cmd("play", Value::Null);
            }
        }
        self.playing.set(true);
        let idx = if !queue.is_empty() {
            self.refs().played.clear();
            self.queue.set(queue.to_vec());
            occurrence_index(queue, track).unwrap_or(0)
        } else {
            let found = occurrence_index(&self.queue.peek(), track);
            found.unwrap_or_else(|| {
                self.queue.write().insert(0, track.clone());
                0
            })
        };
        if self.queue.peek().get(idx).map(|t| t.id.as_str()) != Some(track.id.as_str()) {
            self.queue.write().insert(0, track.clone());
            self.go_to(0);
        } else {
            self.go_to(idx);
        }
        self.check_preload();
    }

    fn reload_at_current_time(&mut self) {
        let t = *self.current_time.peek();
        self.restart_current();
        self.refs().pending_seek = (t > 1.0).then_some(t);
        self.set_time(t);
    }

    fn restart_current(&mut self) {
        {
            let mut r = self.refs();
            r.needs_reload = false;
            if let Some(rest) = r.restored.as_mut() {
                rest.1 = 0.0;
            }
        }
        if self.is_restored_current() {
            self.resume_restored();
            return;
        }
        {
            let mut r = self.refs();
            r.pending_seek = None;
            r.last_cmd = now();
        }
        self.set_time(0.0);
        self.playing.set(true);
        let t = self.current.peek().clone();
        self.load_in_player(t.id, t.title, true);
    }

    pub fn next_track(&mut self, auto: bool) {
        let len = self.queue.peek().len();
        if !*self.account_ok.peek() || len == 0 {
            return;
        }
        let current_id = self.current.peek().id.clone();
        let i = *self.index.peek();
        let repeat = *self.repeat.peek();
        let shuffle = *self.shuffle.peek() && len > 1;
        let mut candidates: Option<Vec<usize>> = None;
        if shuffle {
            let queue = self.queue.peek().clone();
            let mut r = self.refs();
            r.played.insert(current_id.clone());
            let mut c: Vec<usize> = (0..len)
                .filter(|&k| k != i && !r.played.contains(&queue[k].id))
                .collect();
            if c.is_empty() && repeat != Repeat::Off {
                r.played.clear();
                r.played.insert(current_id.clone());
                c = (0..len).filter(|&k| k != i).collect();
            }
            candidates = Some(c);
        }
        let reached_end = candidates.as_ref().map_or(i + 1 >= len, Vec::is_empty);
        // PLAYER-A4 (review #28): "próxima" manual no fim da fila enquanto a
        // continuação automática do rádio carrega fica pendente, em vez de
        // voltar ao início da fila e fazer o rádio descartar a resposta.
        if !auto && reached_end {
            let mut r = self.refs();
            if r.radio_busy && r.radio_auto {
                r.pending_next = true;
                return;
            }
        }
        if auto && repeat == Repeat::Off && reached_end {
            if *self.auto_radio.peek() && !current_id.is_empty() {
                self.continue_with_radio();
                return;
            }
            cmd("pause", Value::Null);
            self.playing.set(false);
            return;
        }
        let rand = |n: usize| (js_sys::Math::random() * n as f64) as usize % n.max(1);
        let next = match candidates {
            Some(c) if !c.is_empty() => c[rand(c.len())],
            _ if shuffle => {
                let k = rand(len - 1);
                if k >= i {
                    k + 1
                } else {
                    k
                }
            }
            _ => (i + 1) % len,
        };
        if self.queue.peek().get(next).map(|t| t.id.as_str()) == Some(current_id.as_str()) {
            self.restart_current();
            return;
        }
        self.direction.set(1);
        self.playing.set(true);
        self.go_to(next);
    }

    pub fn prev_track(&mut self) {
        let len = self.queue.peek().len();
        if !*self.account_ok.peek() || len == 0 {
            return;
        }
        if *self.current_time.peek() > 4.0 {
            if self.is_restored_current() {
                if let Some(r) = self.refs().restored.as_mut() {
                    r.1 = 0.0;
                }
                self.set_time(0.0);
                return;
            }
            if self.track_finished() {
                self.restart_current();
                return;
            }
            cmd("seek", json!(0.0));
            self.set_time(0.0);
            return;
        }
        let i = *self.index.peek();
        let prev = (i + len - 1) % len;
        let same = self.queue.peek().get(prev).map(|t| t.id.clone())
            == Some(self.current.peek().id.clone());
        if same || (i == 0 && *self.repeat.peek() != Repeat::All) {
            self.restart_current();
            return;
        }
        self.direction.set(-1);
        self.playing.set(true);
        self.go_to(prev);
    }

    pub fn seek_to(&mut self, secs: f64) {
        if !*self.account_ok.peek() || *self.is_ad.peek() || !secs.is_finite() {
            return;
        }
        let secs = secs.max(0.0);
        if self.is_restored_current() {
            if let Some(r) = self.refs().restored.as_mut() {
                r.1 = secs;
            }
            self.set_time(secs);
            return;
        }
        if self.track_finished() || self.refs.peek().needs_reload {
            self.restart_current();
            self.refs().pending_seek = (secs > 1.0).then_some(secs);
            self.set_time(secs);
            return;
        }
        cmd("seek", json!(secs));
        self.set_time(secs);
    }

    pub fn toggle_mute(&mut self) {
        let m = !*self.muted.peek();
        self.muted.set(m);
        self.send_volume();
        self.save_prefs();
    }

    /// Atalho de teclado (`Ctrl+↑/↓`, `Shift+Arrow`): aplica já e grava as
    /// preferências 500 ms depois da última tecla (UI-25-07), em vez de
    /// serializar e gravar o `PREFS` inteiro a cada repetição.
    pub fn change_volume(&mut self, v: f64) {
        self.preview_volume(v);
        let gen = {
            let mut r = self.refs();
            r.volume_save_gen = r.volume_save_gen.wrapping_add(1);
            r.volume_save_gen
        };
        let mut this = *self;
        spawn_forever(async move {
            crate::dom::sleep_ms(VOLUME_SAVE_DEBOUNCE_MS).await;
            if this.refs.peek().volume_save_gen == gen {
                this.commit_volume();
            }
        });
    }

    pub fn set_rate(&mut self, v: f64) {
        let v = if v.is_finite() {
            v.clamp(0.5, 2.0)
        } else {
            1.0
        };
        self.rate.set(v);
        cmd("rate", json!(v));
        self.save_prefs();
    }

    pub fn set_repeat(&mut self, r: Repeat) {
        self.repeat.set(r);
        self.check_preload();
        self.save_prefs();
    }

    pub fn toggle_cover_spin(&mut self) {
        let on = !*self.cover_spin.peek();
        self.cover_spin.set(on);
        self.save_prefs();
    }

    pub fn toggle_shuffle(&mut self) {
        let s = !*self.shuffle.peek();
        self.shuffle.set(s);
        self.refs().played.clear();
        self.check_preload();
        self.save_prefs();
    }

    fn handle_ended(&mut self) {
        if *self.sleep_timer.peek() == Some(crate::eq::SleepTimer::EndOfTrack) {
            self.sleep_timer.set(None);
            self.playing.set(false);
            self.toasts.show("Timer: reprodução pausada", Kind::Info);
            return;
        }
        if *self.repeat.peek() == Repeat::One {
            self.restart_current();
        } else {
            self.next_track(true);
        }
    }

    fn skip_unavailable(&mut self) {
        if self.queue.peek().len() > 1 && self.refs.peek().unavailable_skips < 3 {
            self.refs().unavailable_skips += 1;
            self.toasts
                .show("Faixa indisponível no YouTube Music: pulando", Kind::Info);
            self.next_track(true);
            return;
        }
        self.refs().unavailable_skips = 0;
        self.toasts.show(
            "Esta faixa não está disponível no YouTube Music.",
            Kind::Error,
        );
    }

    fn on_media_action(&mut self, action: &str) {
        // PLAYER-A7: tecla de mídia sem faixa ou sem fila não mexe em
        // `playing` (antes virava "tocando" sem nada tocar).
        if !media_action_allowed(
            !self.current.peek().id.is_empty(),
            !self.queue.peek().is_empty(),
        ) {
            return;
        }
        let playing = *self.playing.peek();
        match action {
            "toggle" => self.toggle_play(),
            "play" if !playing => self.toggle_play(),
            "pause" if playing => self.toggle_play(),
            "next" => self.next_track(false),
            "previous" => self.prev_track(),
            _ => {}
        }
    }

    pub fn play_next(&mut self, track: &Track) -> QueueResult {
        let current = self.current.peek().id.clone();
        if current.is_empty() || self.queue.peek().is_empty() {
            self.play_track(track, &[]);
            return QueueResult::Ok;
        }
        if track.id == current {
            return QueueResult::Current;
        }
        let mut rest: Vec<Track> = self
            .queue
            .peek()
            .iter()
            .filter(|t| t.id != track.id)
            .cloned()
            .collect();
        let at = rest
            .iter()
            .position(|t| t.id == current)
            .unwrap_or_else(|| (*self.index.peek()).min(rest.len().saturating_sub(1)));
        rest.insert((at + 1).min(rest.len()), track.clone());
        self.queue.set(rest);
        self.index.set(at);
        self.check_preload();
        QueueResult::Ok
    }

    pub fn add_to_queue(&mut self, track: &Track) -> QueueResult {
        let current = self.current.peek().id.clone();
        if current.is_empty() || self.queue.peek().is_empty() {
            self.play_track(track, &[]);
            return QueueResult::Ok;
        }
        if track.id == current {
            return QueueResult::Current;
        }
        if self.queue.peek().iter().any(|t| t.id == track.id) {
            return QueueResult::Exists;
        }
        self.queue.write().push(track.clone());
        self.check_preload();
        QueueResult::Ok
    }

    pub fn start_radio(&mut self, seed: Track) {
        self.radio(Some(seed));
    }

    fn continue_with_radio(&mut self) {
        self.radio(None);
    }

    fn radio(&mut self, seed_track: Option<Track>) {
        if self.refs.peek().radio_busy {
            if seed_track.is_none() {
                self.refs().pending_next = true;
            }
            return;
        }
        let seed = seed_track
            .as_ref()
            .map_or_else(|| self.current.peek().id.clone(), |t| t.id.clone());
        if seed.is_empty() {
            return;
        }
        {
            let mut r = self.refs();
            r.radio_busy = true;
            r.radio_auto = seed_track.is_none();
        }
        let mut this = *self;
        spawn_forever(async move {
            let res = bridge::invoke::<_, RelatedData>("ytm_related", &json!({ "id": seed })).await;
            this.refs().radio_busy = false;
            let skip_again = std::mem::take(&mut this.refs().pending_next);
            if seed_track.is_none() && this.current.peek().id != seed {
                return;
            }
            let latest = this.queue.peek().clone();
            let fresh: Vec<Track> = res
                .map(|r| r.tracks)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| !t.id.is_empty() && !latest.iter().any(|q| q.id == t.id))
                .take(25)
                .collect();
            if fresh.is_empty() {
                if seed_track.is_some() {
                    this.toasts
                        .show("Não foi possível criar o rádio desta faixa.", Kind::Error);
                } else {
                    cmd("pause", Value::Null);
                    this.playing.set(false);
                }
                return;
            }
            this.refs().played.clear();
            let n = fresh.len();
            match seed_track {
                Some(seed_t) => {
                    let mut with_seed = latest;
                    if !with_seed.iter().any(|t| t.id == seed) {
                        with_seed.push(seed_t.clone());
                    }
                    let idx = with_seed.iter().position(|t| t.id == seed).unwrap_or(0);
                    let mut next = with_seed[..=idx].to_vec();
                    next.extend(fresh);
                    next.extend(with_seed[idx + 1..].iter().cloned());
                    this.queue.set(next);
                    this.playing.set(true);
                    this.go_to(idx);
                    this.check_preload();
                    this.toasts.show(
                        format!(
                            "Rádio a partir de \"{}\": {n} músicas parecidas na fila",
                            seed_t.title
                        ),
                        Kind::Info,
                    );
                }
                None => {
                    let at = latest.len();
                    let mut next = latest;
                    next.extend(fresh);
                    this.queue.set(next);
                    this.playing.set(true);
                    this.go_to(at);
                    this.toasts
                        .show("Fila acabou: tocando músicas parecidas", Kind::Info);
                    if skip_again {
                        this.next_track(false);
                    }
                }
            }
        });
    }
}

fn preload(id: String) {
    spawn_forever(async move {
        let _ = bridge::invoke::<_, ()>("player_preload", &json!({ "videoId": id })).await;
    });
}

fn tracing_warn(msg: &str) {
    web_sys::console::warn_1(&msg.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_state_gives_same_session_snapshot() {
        // PLAYER-A8: o `save_session` pula a gravação quando o snapshot não
        // muda; isso depende de o snapshot ser determinístico.
        let q = vec![Track {
            id: "aaaaaaaaaaa".into(),
            duration: 100.0,
            ..Track::default()
        }];
        assert_eq!(session_snapshot(&q, 0, 12.4), session_snapshot(&q, 0, 12.9));
        assert_ne!(session_snapshot(&q, 0, 12.4), session_snapshot(&q, 0, 13.0));
    }

    #[test]
    fn occurrence_index_prefers_same_set_video_id() {
        let occ = |svid: &str| Track {
            id: "aaaaaaaaaaa".into(),
            set_video_ids: vec![svid.into()],
            ..Track::default()
        };
        let q = vec![occ("SV1"), occ("SV2")];
        assert_eq!(occurrence_index(&q, &q[1]), Some(1));
        assert_eq!(occurrence_index(&q, &occ("SV9")), Some(0));
        assert_eq!(occurrence_index(&q, &Track::default()), None);
    }

    #[test]
    fn media_error_message_is_short_and_clean() {
        assert_eq!(media_error_message(""), "Erro ao tocar esta faixa.");
        assert_eq!(
            media_error_message(
                " MEDIA_ERR_NETWORK
"
            ),
            "Erro ao tocar esta faixa (MEDIA_ERR_NETWORK)."
        );
        assert!(media_error_message(&"x".repeat(500)).chars().count() < 120);
    }

    #[test]
    fn media_keys_need_track_and_queue() {
        assert!(media_action_allowed(true, true));
        assert!(!media_action_allowed(false, true));
        assert!(!media_action_allowed(true, false));
    }

    #[test]
    fn session_keeps_exact_duplicate_occurrence() {
        let occ = |svid: &str| Track {
            id: "aaaaaaaaaaa".into(),
            title: "Repetida".into(),
            duration: 100.0,
            set_video_ids: vec![svid.into()],
            copies: Some(2),
            ..Track::default()
        };
        let queue = vec![occ("SV1"), occ("SV2")];
        // PLAYER-A2: a segunda ocorrência volta como segunda, com o setVideoId.
        let (q, i, t) = parse_session(&session_snapshot(&queue, 1, 42.7)).unwrap();
        assert_eq!(i, 1);
        assert_eq!(t, 42.0);
        assert_eq!(q[1].set_video_ids, vec!["SV2".to_owned()]);
        assert_eq!(q[1].copies, Some(2));
        // Índice salvo desalinhado: o setVideoId acha a ocorrência certa.
        let mut v = session_snapshot(&queue, 1, 0.0);
        v["index"] = json!(0);
        v["queue"] = json!([
            v["queue"][0].clone(),
            json!({"id": "bbbbbbbbbbb"}),
            v["queue"][1].clone()
        ]);
        let (_, i, _) = parse_session(&v).unwrap();
        assert_eq!(i, 2);
    }

    #[test]
    fn session_restore_checks_ids_index_and_time() {
        let v = json!({
            "queue": [{"id": "aaaaaaaaaaa", "title": "A", "duration": 100.0}, {"id": "bad"}, {"id": "bbbbbbbbbbb", "duration": 50.0}],
            "index": 0,
            "currentId": "bbbbbbbbbbb",
            "time": 70.0
        });
        let (q, i, t) = parse_session(&v).unwrap();
        assert_eq!(q.len(), 2);
        assert_eq!(q[1].title, "Sem título");
        assert_eq!(i, 1);
        assert_eq!(t, 0.0, "tempo além da duração começa do 0");
        assert!(parse_session(&json!({ "queue": [] })).is_none());
        let (_, i, t) = parse_session(&json!({ "queue": [{"id": "aaaaaaaaaaa", "duration": 100.0}], "index": 9, "time": 12.0 })).unwrap();
        assert_eq!((i, t), (0, 12.0));
    }
}
