use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::decode::{self, Source};
use crate::dsp::{Glide, Split};
use crate::resample::Resampler;
use crate::stretch::Stretch;
use crate::RATE;

const RING_SECONDS: usize = 16;
const SILENCE: f32 = 0.001;
const NO_GAIN: u32 = u32::MAX;
const TARGET_LUFS: f64 = -14.0;
const REPLAYGAIN_LUFS: f64 = -18.0;
const MAX_BOOST: f64 = 6.0;
const MAX_CUT: f64 = -20.0;

#[derive(Default)]
pub struct Shared {
    pub ended: AtomicBool,
    pub failed: AtomicBool,
    pub error: Mutex<String>,
    pub lead: AtomicU64,
    pub loud: AtomicBool,
    pub tail: AtomicU64,
    pub frames: AtomicU64,
    gain: AtomicU32,
}

impl Shared {
    pub fn set_loudness(&self, lufs: f64) {
        let gain = (TARGET_LUFS - lufs).clamp(MAX_CUT, MAX_BOOST) as f32;
        self.gain.store(gain.to_bits(), Ordering::Release);
    }

    pub fn gain_db(&self) -> Option<f32> {
        let bits = self.gain.load(Ordering::Acquire);
        (bits != NO_GAIN).then(|| f32::from_bits(bits))
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Blend {
    #[default]
    Linear,
    Smooth,
    Bass,
}

impl Blend {
    pub fn from_key(key: &str) -> Self {
        match key {
            "smooth" => Self::Smooth,
            "bass" => Self::Bass,
            _ => Self::Linear,
        }
    }

    fn gains(self, x: f32) -> (f32, f32) {
        match self {
            Self::Linear => (x, x),
            Self::Smooth => {
                let g = (x * std::f32::consts::FRAC_PI_2).sin();
                (g, g)
            }
            Self::Bass => (x, ((x - 0.4) * 5.0).clamp(0.0, 1.0)),
        }
    }
}

#[derive(Clone, Copy)]
struct Fade {
    at: u32,
    len: u32,
    rising: bool,
    from: f32,
    blend: Blend,
}

pub struct Deck {
    pub token: u64,
    pub rx: Consumer<f32>,
    pub shared: Arc<Shared>,
    pub start: f64,
    pulled: u64,
    stretch: Stretch,
    norm: Glide,
    norm_ready: bool,
    fade: Option<Fade>,
    level: f32,
    split: Split,
}

pub struct Request {
    pub token: u64,
    pub path: PathBuf,
    pub at: f64,
    pub gain: Option<f64>,
    pub loudness: Option<f64>,
}

fn feed(tx: &mut Producer<f32>, mut data: &[f32]) -> bool {
    while !data.is_empty() {
        if tx.is_abandoned() {
            return false;
        }
        let n = (tx.slots() & !1).min(data.len());
        if n == 0 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if tx.push_entire_slice(&data[..n]).is_err() {
            return false;
        }
        data = &data[n..];
    }
    true
}

struct Edges {
    seen: u64,
    last_loud: u64,
}

impl Edges {
    fn scan(&mut self, shared: &Shared, data: &[f32]) {
        for f in data.as_chunks::<2>().0 {
            self.seen += 1;
            if f[0].abs().max(f[1].abs()) > SILENCE {
                if self.last_loud == 0 {
                    shared.lead.store(self.seen - 1, Ordering::Release);
                    shared.loud.store(true, Ordering::Release);
                }
                self.last_loud = self.seen;
            }
        }
    }
}

fn decode_into(
    mut tx: Producer<f32>,
    shared: &Shared,
    path: &std::path::Path,
    at: f64,
) -> Result<(), String> {
    let mut source = Source::open(path, at)?;
    if let Some(n) = source.frames {
        let frames = n as f64 * f64::from(RATE) / f64::from(source.rate);
        shared
            .frames
            .store(frames.round() as u64, Ordering::Release);
    }
    let mut resampler = Resampler::new(source.rate, RATE)?;
    let mut edges = Edges {
        seen: 0,
        last_loud: 0,
    };
    let (mut raw, mut wide) = (Vec::new(), Vec::new());
    loop {
        let more = source.read(&mut raw)?;
        let data = match &mut resampler {
            Some(r) => {
                wide.clear();
                if more {
                    r.process(&raw, &mut wide);
                } else {
                    r.finish(&mut wide);
                }
                &wide
            }
            None => &raw,
        };
        edges.scan(shared, data);
        if !feed(&mut tx, data) {
            return Ok(());
        }
        if !more {
            break;
        }
    }
    let total = (at * f64::from(RATE)).round() as u64 + edges.seen;
    shared.frames.store(total, Ordering::Release);
    shared
        .tail
        .store(edges.seen - edges.last_loud, Ordering::Release);
    Ok(())
}

impl Deck {
    pub fn open(req: Request, on_measured: impl FnOnce(f64) + Send + 'static) -> Self {
        let (tx, rx) = RingBuffer::new(RING_SECONDS * RATE as usize * 2);
        let shared = Arc::new(Shared::default());
        shared.gain.store(NO_GAIN, Ordering::Relaxed);
        let known = req.gain.map(|g| REPLAYGAIN_LUFS - g).or(req.loudness);
        if let Some(lufs) = known {
            shared.set_loudness(lufs);
        }
        let worker = Arc::clone(&shared);
        let (path, at) = (req.path.clone(), req.at.max(0.0));
        let spawned = std::thread::Builder::new()
            .name("decode".into())
            .spawn(move || {
                let work = std::panic::AssertUnwindSafe(|| decode_into(tx, &worker, &path, at));
                let result = std::panic::catch_unwind(work)
                    .unwrap_or_else(|_| Err("arquivo danificado ou não suportado".into()));
                if let Err(e) = result {
                    *worker.error.lock().unwrap_or_else(|p| p.into_inner()) = e;
                    worker.failed.store(true, Ordering::Release);
                }
                worker.ended.store(true, Ordering::Release);
            });
        if spawned.is_err() {
            shared.failed.store(true, Ordering::Release);
            shared.ended.store(true, Ordering::Release);
        }
        if known.is_none() {
            let weak = Arc::downgrade(&shared);
            let path = req.path;
            let _ = std::thread::Builder::new()
                .name("loudness".into())
                .spawn(move || {
                    let found = std::panic::catch_unwind(|| {
                        decode::loudness(&path, || weak.strong_count() == 0)
                    });
                    if let Ok(Some(lufs)) = found {
                        if let Some(s) = weak.upgrade() {
                            s.set_loudness(lufs);
                        }
                        on_measured(lufs);
                    }
                });
        }
        Self {
            token: req.token,
            rx,
            shared,
            start: req.at.max(0.0),
            pulled: 0,
            stretch: Stretch::default(),
            norm: Glide::new(1.0, 150.0),
            norm_ready: false,
            fade: None,
            level: 1.0,
            split: Split::default(),
        }
    }

    pub fn buffered(&self) -> usize {
        self.rx.slots() / 2
    }

    pub fn ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn ready(&self, frames: usize) -> bool {
        self.ended() || self.buffered() >= frames
    }

    pub fn position(&self) -> f64 {
        let played = self.pulled.saturating_sub(self.stretch.held() as u64);
        self.start + played as f64 / f64::from(RATE)
    }

    pub fn duration(&self) -> f64 {
        self.shared.frames.load(Ordering::Acquire) as f64 / f64::from(RATE)
    }

    pub fn remaining(&self) -> Option<usize> {
        self.ended().then(|| self.buffered() + self.stretch.held())
    }

    pub fn music_left(&self) -> Option<usize> {
        let tail = self.shared.tail.load(Ordering::Acquire) as usize;
        self.remaining().map(|r| r.saturating_sub(tail))
    }

    pub fn fade_in(&mut self, frames: u32, blend: Blend) {
        self.level = 0.0;
        self.fade = Some(Fade {
            at: 0,
            len: frames.max(1),
            rising: true,
            from: 1.0,
            blend,
        });
    }

    pub fn fade_out(&mut self, frames: u32, blend: Blend) {
        self.fade = Some(Fade {
            at: 0,
            len: frames.max(1),
            rising: false,
            from: self.level,
            blend,
        });
    }

    pub fn faded_out(&self) -> bool {
        self.fade.is_some_and(|f| !f.rising && f.at >= f.len)
    }

    pub fn skip(&mut self, frames: usize) {
        let n = frames.min(self.buffered());
        if let Ok(chunk) = self.rx.read_chunk(n * 2) {
            chunk.commit_all();
            self.pulled += n as u64;
        }
    }

    pub fn render(
        &mut self,
        out: &mut [f32],
        rate: f64,
        keep_pitch: bool,
        normalize: bool,
    ) -> usize {
        let ended = self.ended();
        let (rx, pulled) = (&mut self.rx, &mut self.pulled);
        let mut pull = |o: &mut [f32]| {
            let n = (rx.slots() & !1).min(o.len());
            if n > 0 && rx.pop_entire_slice(&mut o[..n]).is_ok() {
                *pulled += n as u64 / 2;
                n / 2
            } else {
                0
            }
        };
        let n = self.stretch.render(out, rate, keep_pitch, ended, &mut pull);
        let gain = match self.shared.gain_db().filter(|_| normalize) {
            Some(g) => crate::dsp::db(g),
            None => 1.0,
        };
        self.norm.target = gain;
        if !self.norm_ready {
            self.norm.snap(gain);
            self.norm_ready = true;
        }
        for f in out[..n * 2].as_chunks_mut::<2>().0 {
            let g = self.norm.next();
            f[0] *= g;
            f[1] *= g;
        }
        if let Some(fade) = self.fade.as_mut() {
            for f in out[..n * 2].as_chunks_mut::<2>().0 {
                let x = (fade.at as f32 / fade.len as f32).min(1.0);
                let (high, low) = fade.blend.gains(if fade.rising { x } else { 1.0 - x });
                let (high, low) = (high * fade.from, low * fade.from);
                self.level = high;
                for (c, v) in f.iter_mut().enumerate() {
                    let bass = self.split.low(c, *v);
                    *v = if high == low {
                        *v * high
                    } else {
                        (*v - bass) * high + bass * low
                    };
                }
                fade.at = fade.at.saturating_add(1);
            }
            if fade.rising && fade.at >= fade.len {
                self.level = 1.0;
                self.fade = None;
            }
        }
        n
    }
}
