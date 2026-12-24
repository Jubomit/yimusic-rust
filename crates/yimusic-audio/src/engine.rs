use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::deck::{Blend, Deck, Request};
use crate::dsp::{db, BANDS};
use crate::mixer::{Mixer, Signal};
use crate::output::{self, Output};
use crate::spectrum::Analyzer;

const TICK: Duration = Duration::from_millis(33);
const IDLE_TICK: Duration = Duration::from_millis(500);
const STATE_EVERY: Duration = Duration::from_millis(200);
const IDLE_CLOSE: Duration = Duration::from_secs(30);
const DEVICE_CHECK: Duration = Duration::from_secs(2);
const REOPEN_EVERY: Duration = Duration::from_millis(700);
const SLEEP_FADE: Duration = Duration::from_secs(60);
const MAX_CROSSFADE: f64 = 12.0;

#[derive(Clone, Debug)]
pub struct Song {
    pub token: u64,
    pub id: String,
    pub path: PathBuf,
    pub at: f64,
    pub gain: Option<f64>,
    pub loudness: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    Volume(f64),
    Eq([f64; BANDS]),
    Preamp(f64),
    Normalize(bool),
    Compressor(bool),
    Rate(f64),
    KeepPitch(bool),
    Gapless(bool),
    Crossfade(f64),
    SkipSilence(bool),
    Spectrum(bool),
}

#[derive(Debug)]
enum Command {
    Load(Song, bool),
    Stage(Option<Song>),
    Play,
    Pause,
    Stop,
    Seek(f64),
    Set(Setting),
    Blend(String),
    Device(String),
    Sleep(Option<Duration>),
    Relocate(PathBuf, PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub token: u64,
    pub id: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub buffering: bool,
    pub ended: bool,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    State(State),
    Advanced { token: u64, id: String },
    Spectrum(Vec<u8>),
    Measured { id: String, loudness: f64 },
    Slept,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Config {
    pub muted: bool,
    pub null: bool,
}

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Command>,
}

type Sink = Arc<dyn Fn(Event) + Send + Sync>;

struct Worker {
    mixer: Arc<Mutex<Mixer>>,
    config: Config,
    sink: Sink,
    output: Option<Output>,
    device: String,
    song: Option<Song>,
    staged: Option<Song>,
    state: State,
    sent: State,
    sent_at: Instant,
    checked: Instant,
    tried: Option<Instant>,
    idle_since: Instant,
    sleep_at: Option<Instant>,
    analyzer: Analyzer,
    moved: Option<(PathBuf, PathBuf)>,
}

fn finite(v: f64, low: f64, high: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v.clamp(low, high)
    } else {
        fallback
    }
}

impl Worker {
    fn new(config: Config, sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let now = Instant::now();
        Self {
            mixer: Arc::new(Mutex::new(Mixer::default())),
            config,
            sink: Arc::new(sink),
            output: None,
            device: String::new(),
            song: None,
            staged: None,
            state: State::default(),
            sent: State::default(),
            sent_at: now,
            checked: now,
            tried: None,
            idle_since: now,
            sleep_at: None,
            analyzer: Analyzer::default(),
            moved: None,
        }
    }

    fn mix(&self) -> MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn located(&self, path: &Path) -> PathBuf {
        self.moved
            .as_ref()
            .and_then(|(from, to)| Some(to.join(path.strip_prefix(from).ok()?)))
            .unwrap_or_else(|| path.to_owned())
    }

    fn deck(&self, song: &Song) -> Deck {
        let (sink, id) = (Arc::clone(&self.sink), song.id.clone());
        Deck::open(
            Request {
                token: song.token,
                path: self.located(&song.path),
                at: song.at,
                gain: song.gain,
                loudness: song.loudness,
            },
            move |loudness| sink(Event::Measured { id, loudness }),
        )
    }

    fn sweep(&self) {
        let mut old = Vec::with_capacity(16);
        std::mem::swap(&mut self.mix().trash, &mut old);
    }

    fn open_output(&mut self) {
        if self.output.is_some() {
            return;
        }
        if self.tried.is_some_and(|t| t.elapsed() < REOPEN_EVERY) {
            return;
        }
        let first = self.tried.is_none();
        self.tried = Some(Instant::now());
        if self.config.null {
            self.output = Some(Output::null(&self.mixer));
        } else {
            match Output::open(&self.mixer, &self.device, self.config.muted) {
                Ok(o) => self.output = Some(o),
                Err(e) if first => tracing::warn!("{e}"),
                Err(_) => {}
            }
        }
        if self.output.is_some() {
            self.tried = None;
            self.checked = Instant::now();
        }
    }

    fn watch_output(&mut self) {
        let playing = self.state.playing;
        if self.output.as_ref().is_some_and(Output::lost) {
            self.output = None;
            self.tried = None;
        }
        if playing || !self.mix().silent() {
            self.idle_since = Instant::now();
        }
        if self.output.is_some() && !playing && self.idle_since.elapsed() > IDLE_CLOSE {
            self.output = None;
        }
        if playing && self.output.is_none() {
            self.open_output();
        }
        if playing && !self.config.null && self.checked.elapsed() > DEVICE_CHECK {
            self.checked = Instant::now();
            let current = self.output.as_ref().and_then(Output::id).map(str::to_owned);
            let wanted = if self.device.is_empty() {
                output::default_id()
            } else {
                let back = output::devices().into_iter().find(|d| d.id == self.device);
                back.map(|d| d.id).or_else(output::default_id)
            };
            if wanted.is_some() && self.output.is_some() && wanted != current {
                self.output = None;
                self.open_output();
            }
        }
    }

    fn apply(&mut self, setting: Setting) {
        let mut m = self.mix();
        match setting {
            Setting::Volume(v) => m.volume.target = finite(v, 0.0, 1.0, 0.0) as f32,
            Setting::Eq(g) => m.set_eq(g.map(|v| finite(v, -12.0, 12.0, 0.0) as f32)),
            Setting::Preamp(v) => m.preamp.target = db(finite(v, -12.0, 12.0, 0.0) as f32),
            Setting::Normalize(on) => m.normalize = on,
            Setting::Compressor(on) => m.compressor.on = on,
            Setting::Rate(v) => m.rate = finite(v, 0.5, 2.0, 1.0),
            Setting::KeepPitch(on) => m.keep_pitch = on,
            Setting::Gapless(on) => m.gapless = on,
            Setting::Crossfade(v) => m.crossfade = finite(v, 0.0, MAX_CROSSFADE, 0.0),
            Setting::SkipSilence(on) => m.skip_silence = on,
            Setting::Spectrum(on) => {
                m.spectrum = on;
                m.recent.clear();
            }
        }
    }

    fn set_playing(&mut self, on: bool) {
        if on {
            self.tried = None;
            self.open_output();
        }
        self.state.playing = on;
        self.mix().playing = on;
    }

    fn load(&mut self, song: Song, autoplay: bool) {
        let deck = self.deck(&song);
        self.mix().load(deck);
        self.state = State {
            token: song.token,
            id: song.id.clone(),
            position: song.at,
            buffering: true,
            ..State::default()
        };
        self.song = Some(song);
        self.staged = None;
        self.set_playing(autoplay);
    }

    fn seek(&mut self, at: f64) {
        let at = finite(at, 0.0, f64::MAX, 0.0);
        let Some(mut song) = self.song.clone() else {
            return;
        };
        let known = self.state.duration;
        song.at = if known > 0.5 { at.min(known - 0.2) } else { at };
        let gain = self.mix().current.as_ref().and_then(|d| d.shared.gain_db());
        if let Some(g) = gain {
            song.loudness = Some(-14.0 - f64::from(g));
            song.gain = None;
        }
        let deck = self.deck(&song);
        let mut m = self.mix();
        if m.advancing() {
            return;
        }
        if m.current.is_some() {
            m.seek(deck);
        } else {
            m.load(deck);
        }
        drop(m);
        self.state.position = song.at;
        self.state.ended = false;
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load(song, autoplay) => self.load(song, autoplay),
            Command::Stage(song) => {
                let deck = song.as_ref().map(|s| self.deck(s));
                let signals = {
                    let mut m = self.mix();
                    m.stage(deck);
                    m.signals.drain(..).collect()
                };
                self.settle(signals);
                self.staged = song;
            }
            Command::Play => self.set_playing(true),
            Command::Pause => self.set_playing(false),
            Command::Stop => {
                self.set_playing(false);
                self.mix().stop();
                self.song = None;
                self.staged = None;
                self.state = State::default();
            }
            Command::Seek(at) => self.seek(at),
            Command::Set(s) => self.apply(s),
            Command::Blend(key) => self.mix().blend = Blend::from_key(&key),
            Command::Device(id) => {
                if self.device != id {
                    self.device = id;
                    self.output = None;
                    self.tried = None;
                }
            }
            Command::Sleep(after) => {
                self.sleep_at = after.map(|d| Instant::now() + d);
                self.mix().sleep.target = 1.0;
            }
            Command::Relocate(from, to) => self.moved = Some((from, to)),
        }
    }

    fn tick_sleep(&mut self) {
        let Some(at) = self.sleep_at else { return };
        let left = at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.sleep_at = None;
            if self.state.playing {
                self.set_playing(false);
            }
            self.mix().sleep.target = 1.0;
            (self.sink)(Event::Slept);
        } else {
            let gain = (left.as_secs_f32() / SLEEP_FADE.as_secs_f32()).min(1.0);
            self.mix().sleep.target = gain;
        }
    }

    fn settle(&mut self, signals: Vec<Signal>) {
        for s in signals {
            match s {
                Signal::Advanced { to, .. } => {
                    if let Some(song) = self.staged.take_if(|s| s.token == to) {
                        self.state = State {
                            token: to,
                            id: song.id.clone(),
                            playing: self.state.playing,
                            ..State::default()
                        };
                        (self.sink)(Event::Advanced {
                            token: to,
                            id: song.id.clone(),
                        });
                        self.song = Some(song);
                    }
                }
                Signal::Finished { token } if token == self.state.token => {
                    self.state.ended = true;
                    self.set_playing(false);
                    self.state.position = self.state.duration;
                }
                Signal::Finished { .. } => {}
            }
        }
    }

    fn collect(&mut self) {
        let mut failed_seek = None;
        let (signals, seen) = {
            let mut m = self.mix();
            let signals = m.signals.drain(..).collect();
            if m.seeking.as_ref().is_some_and(Deck::failed) {
                failed_seek = m.seeking.take();
            }
            let position = m.position();
            let seeking = m.seeking.is_some();
            let starved = m.starved || seeking;
            let seen = m.current.as_ref().map(|d| {
                let error = d.failed().then(|| {
                    d.shared
                        .error
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                });
                (position, d.duration(), starved, error, d.buffered())
            });
            (signals, seen.map(|s| (s, seeking)))
        };
        drop(failed_seek);
        self.settle(signals);
        if let Some(((position, duration, starved, error, buffered), seeking)) = seen {
            self.state.position = position;
            self.state.duration = duration;
            self.state.buffering = starved && self.state.playing;
            if error.is_none() && !seeking {
                self.state.error.clear();
            }
            if let Some(error) = error.filter(|_| buffered == 0) {
                if self.state.error.is_empty() {
                    self.state.error = if error.is_empty() {
                        "arquivo danificado ou não suportado".into()
                    } else {
                        error
                    };
                    self.set_playing(false);
                    self.state.buffering = false;
                }
            }
        }
    }

    fn publish(&mut self) {
        let a = &self.state;
        let b = &self.sent;
        let changed = (a.token, a.playing, a.buffering, a.ended, &a.error)
            != (b.token, b.playing, b.buffering, b.ended, &b.error);
        let moved = a.position != b.position || a.duration != b.duration;
        if changed || (moved && self.sent_at.elapsed() >= STATE_EVERY) {
            self.sent = self.state.clone();
            self.sent_at = Instant::now();
            if self.state.token != 0 {
                (self.sink)(Event::State(self.state.clone()));
            }
        }
    }

    fn publish_spectrum(&mut self) {
        let samples: Vec<f32> = {
            let m = self.mix();
            if !m.spectrum {
                return;
            }
            m.recent.iter().copied().collect()
        };
        if self.state.playing {
            (self.sink)(Event::Spectrum(self.analyzer.bars(&samples)));
        }
    }

    fn run(mut self, rx: Receiver<Command>) {
        loop {
            let wait = if self.state.playing || !self.mix().silent() || self.sleep_at.is_some() {
                TICK
            } else {
                IDLE_TICK
            };
            match rx.recv_timeout(wait) {
                Ok(c) => {
                    self.handle(c);
                    while let Ok(c) = rx.try_recv() {
                        self.handle(c);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.collect();
            self.tick_sleep();
            self.watch_output();
            self.publish();
            self.publish_spectrum();
            self.sweep();
        }
    }
}

impl Engine {
    pub fn new(config: Config, sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker = Worker::new(config, sink);
        let spawned = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || worker.run(rx));
        if let Err(e) = spawned {
            tracing::error!("motor de áudio não iniciou: {e}");
        }
        Self { tx }
    }

    fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    pub fn load(&self, song: Song, autoplay: bool) {
        self.send(Command::Load(song, autoplay));
    }

    pub fn stage(&self, song: Option<Song>) {
        self.send(Command::Stage(song));
    }

    pub fn play(&self) {
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.send(Command::Pause);
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    pub fn seek(&self, at: f64) {
        self.send(Command::Seek(at));
    }

    pub fn set(&self, s: Setting) {
        self.send(Command::Set(s));
    }

    pub fn relocate(&self, from: &Path, to: &Path) {
        self.send(Command::Relocate(from.to_owned(), to.to_owned()));
    }

    pub fn blend(&self, key: &str) {
        self.send(Command::Blend(key.to_owned()));
    }

    pub fn device(&self, id: &str) {
        self.send(Command::Device(id.to_owned()));
    }

    pub fn sleep(&self, after: Option<Duration>) {
        self.send(Command::Sleep(after));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(token: u64, name: &str, at: f64) -> Song {
        Song {
            token,
            id: name.into(),
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
            at,
            gain: None,
            loudness: Some(-14.0),
        }
    }

    fn settled(ok: impl Fn() -> bool) {
        let started = Instant::now();
        while !ok() {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn worker() -> (Worker, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let mut w = Worker::new(Config::default(), move |e| {
            let _ = tx.send(e);
        });
        w.load(song(1, "tone.flac", 2.5), false);
        w.handle(Command::Stage(Some(song(2, "tone.mp3", 0.0))));
        settled(|| {
            let m = w.mix();
            [&m.current, &m.next]
                .iter()
                .all(|d| d.as_ref().is_some_and(Deck::ended))
        });
        w.state.playing = true;
        w.mix().playing = true;
        (w, rx)
    }

    fn render(w: &Worker, seconds: f64) {
        let frames = (seconds * f64::from(crate::RATE)) as usize;
        w.mix().render(&mut vec![0.0; frames * 2]);
    }

    fn advanced(rx: &Receiver<Event>) -> Vec<u64> {
        rx.try_iter()
            .filter_map(|e| match e {
                Event::Advanced { token, .. } => Some(token),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn cancelling_after_the_change_keeps_the_new_song() {
        let (mut w, rx) = worker();
        render(&w, 1.0);
        assert!(w.mix().advancing());
        w.handle(Command::Stage(None));
        w.collect();
        assert_eq!(advanced(&rx), [2]);
        assert_eq!((w.state.token, w.state.id.as_str()), (2, "tone.mp3"));
        render(&w, 4.0);
        w.collect();
        assert!(w.state.ended);
    }

    #[test]
    fn cancelling_before_the_change_drops_the_next_song() {
        let (mut w, rx) = worker();
        w.handle(Command::Stage(None));
        render(&w, 1.0);
        w.collect();
        assert!(advanced(&rx).is_empty());
        assert_eq!((w.state.token, w.state.ended), (1, true));
    }

    #[test]
    fn a_late_seek_does_not_bring_the_old_song_back() {
        let (mut w, rx) = worker();
        render(&w, 1.0);
        w.handle(Command::Seek(1.0));
        w.collect();
        assert_eq!(advanced(&rx), [2]);
        assert!(w.mix().seeking.is_none());
        assert_eq!(w.mix().current.as_ref().map(|d| d.token), Some(2));
        w.handle(Command::Seek(1.0));
        assert_eq!(w.mix().seeking.as_ref().map(|d| d.token), Some(2));
    }

    #[test]
    fn a_seek_right_after_loading_is_kept() {
        let (mut w, rx) = worker();
        render(&w, 1.0);
        w.load(song(3, "tone.flac", 0.0), false);
        w.handle(Command::Seek(1.0));
        w.collect();
        assert!(advanced(&rx).is_empty());
        assert_eq!(w.mix().seeking.as_ref().map(|d| d.token), Some(3));
    }
}
