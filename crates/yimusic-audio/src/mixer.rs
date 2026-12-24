use std::collections::VecDeque;

use crate::deck::{Blend, Deck};
use crate::dsp::{Compressor, Equalizer, Glide, Limiter, BANDS};
use crate::RATE;

const BLOCK: usize = 256;
const READY: usize = RATE as usize / 20;
const MS: u32 = RATE / 1000;
const SEEK_FADE: u32 = 10 * MS;
const CUT_FADE: u32 = 30 * MS;
const MAX_LEAD: usize = 8 * RATE as usize;
const SPECTRUM_KEEP: usize = 2048;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Signal {
    Advanced { from: u64, to: u64 },
    Finished { token: u64 },
}

pub struct Mixer {
    pub current: Option<Deck>,
    pub next: Option<Deck>,
    pub seeking: Option<Deck>,
    pub leaving: Vec<Deck>,
    pub signals: VecDeque<Signal>,
    pub trash: Vec<Deck>,
    pub playing: bool,
    pub starved: bool,
    pub rate: f64,
    pub keep_pitch: bool,
    pub normalize: bool,
    pub gapless: bool,
    pub crossfade: f64,
    pub blend: Blend,
    pub skip_silence: bool,
    pub spectrum: bool,
    pub recent: VecDeque<f32>,
    pub volume: Glide,
    pub sleep: Glide,
    pub preamp: Glide,
    pub eq: Equalizer,
    pub compressor: Compressor,
    limiter: Limiter,
    gate: f32,
    scratch: Vec<f32>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            current: None,
            next: None,
            seeking: None,
            leaving: Vec::with_capacity(8),
            signals: VecDeque::with_capacity(16),
            trash: Vec::with_capacity(16),
            playing: false,
            starved: false,
            rate: 1.0,
            keep_pitch: true,
            normalize: true,
            gapless: true,
            crossfade: 0.0,
            blend: Blend::Linear,
            skip_silence: false,
            spectrum: false,
            recent: VecDeque::with_capacity(SPECTRUM_KEEP + 2),
            volume: Glide::new(0.64, 15.0),
            sleep: Glide::new(1.0, 30.0),
            preamp: Glide::new(1.0, 30.0),
            eq: Equalizer::default(),
            compressor: Compressor::default(),
            limiter: Limiter::default(),
            gate: 0.0,
            scratch: vec![0.0; BLOCK * 2],
        }
    }
}

impl Mixer {
    pub fn set_eq(&mut self, gains: [f32; BANDS]) {
        self.eq.target = gains;
    }

    pub fn silent(&self) -> bool {
        self.gate == 0.0 && !self.playing
    }

    fn retire(&mut self, deck: Option<Deck>, fade: u32) {
        let Some(mut d) = deck else { return };
        if self.gate == 0.0 {
            self.trash.push(d);
            return;
        }
        d.fade_out(fade, Blend::Linear);
        self.leaving.push(d);
    }

    pub fn advancing(&self) -> bool {
        self.signals
            .iter()
            .any(|s| matches!(s, Signal::Advanced { .. }))
    }

    pub fn load(&mut self, deck: Deck) {
        self.signals.clear();
        let (seek, next) = (self.seeking.take(), self.next.take());
        self.trash.extend(seek);
        self.trash.extend(next);
        let old = self.current.replace(deck);
        self.retire(old, CUT_FADE);
        self.starved = true;
    }

    pub fn stop(&mut self) {
        let (seek, next) = (self.seeking.take(), self.next.take());
        self.trash.extend(seek);
        self.trash.extend(next);
        let old = self.current.take();
        self.retire(old, CUT_FADE);
    }

    pub fn stage(&mut self, deck: Option<Deck>) {
        let old = std::mem::replace(&mut self.next, deck);
        self.trash.extend(old);
    }

    pub fn seek(&mut self, deck: Deck) {
        let old = self.seeking.replace(deck);
        self.trash.extend(old);
    }

    pub fn position(&self) -> f64 {
        self.seeking
            .as_ref()
            .or(self.current.as_ref())
            .map_or(0.0, Deck::position)
    }

    fn advance(&mut self) -> bool {
        let Some(next) = self.next.take() else {
            return false;
        };
        let to = next.token;
        if let Some(old) = self.current.replace(next) {
            self.signals.push_back(Signal::Advanced {
                from: old.token,
                to,
            });
            self.leaving.push(old);
        }
        let seek = self.seeking.take();
        self.trash.extend(seek);
        true
    }

    fn transitions(&mut self) {
        if self
            .seeking
            .as_ref()
            .is_some_and(|d| d.ready(READY) && !d.failed())
        {
            if let Some(mut fresh) = self.seeking.take() {
                fresh.fade_in(SEEK_FADE, Blend::Linear);
                let old = self.current.replace(fresh);
                self.retire(old, SEEK_FADE);
            }
        }
        if self.seeking.is_some() || self.current.as_ref().is_some_and(Deck::failed) {
            return;
        }
        let Some(left) = self.current.as_ref().and_then(Deck::music_left) else {
            return;
        };
        let ready = self
            .next
            .as_ref()
            .is_some_and(|d| d.ready(READY) && !d.failed());
        if ready && self.crossfade > 0.0 {
            let whole = self.current.as_ref().map_or(0.0, Deck::duration);
            let secs = self.crossfade.min(whole / 3.0);
            let want = (secs * f64::from(RATE) * self.rate) as usize;
            if want > 0 && left <= want {
                let len = ((left as f64 / self.rate) as u32).max(SEEK_FADE);
                let blend = self.blend;
                if let Some(next) = self.next.as_mut() {
                    if next.shared.loud.load(std::sync::atomic::Ordering::Acquire) {
                        let lead = next.shared.lead.load(std::sync::atomic::Ordering::Acquire);
                        next.skip((lead as usize).min(MAX_LEAD));
                    }
                    next.fade_in(len, blend);
                }
                if let Some(cur) = self.current.as_mut() {
                    cur.fade_out(len, blend);
                }
                self.advance();
                return;
            }
        }
        if self.skip_silence && left == 0 {
            if ready {
                if let Some(cur) = self.current.as_mut() {
                    cur.fade_out(SEEK_FADE, Blend::Linear);
                }
                self.advance();
            } else if self.next.is_none() {
                self.finish();
            }
        }
    }

    fn finish(&mut self) {
        if let Some(d) = self.current.take() {
            self.signals.push_back(Signal::Finished { token: d.token });
            self.trash.push(d);
        }
    }

    fn fill_current(&mut self, out: &mut [f32]) {
        let mut done = 0;
        let want = out.len() / 2;
        self.starved = false;
        while done < want {
            let Some(cur) = self.current.as_mut() else {
                return;
            };
            done += cur.render(
                &mut out[done * 2..],
                self.rate,
                self.keep_pitch,
                self.normalize,
            );
            if done >= want {
                return;
            }
            if cur.remaining() != Some(0) {
                self.starved = true;
                return;
            }
            if cur.failed() {
                self.starved = true;
                return;
            }
            let next_ok = self.next.as_ref().is_some_and(|d| !d.failed());
            if next_ok && self.gapless {
                self.advance();
            } else {
                self.finish();
            }
        }
    }

    fn block(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        if self.silent() {
            return;
        }
        self.transitions();
        self.fill_current(out);
        let n = out.len();
        let mut scratch = std::mem::take(&mut self.scratch);
        let mut i = 0;
        while i < self.leaving.len() {
            scratch[..n].fill(0.0);
            let d = &mut self.leaving[i];
            let got = d.render(
                &mut scratch[..n],
                self.rate,
                self.keep_pitch,
                self.normalize,
            );
            for (o, s) in out[..got * 2].iter_mut().zip(&scratch) {
                *o += s;
            }
            if d.faded_out() || d.remaining() == Some(0) || got == 0 {
                let d = self.leaving.swap_remove(i);
                self.trash.push(d);
            } else {
                i += 1;
            }
        }
        self.scratch = scratch;
        for f in out.as_chunks_mut::<2>().0 {
            let g = self.preamp.next();
            f[0] *= g;
            f[1] *= g;
        }
        self.eq.run(out);
        self.compressor.run(out);
        self.limiter.run(out);
        if self.spectrum {
            for f in out.as_chunks::<2>().0 {
                if self.recent.len() >= SPECTRUM_KEEP {
                    self.recent.pop_front();
                }
                self.recent.push_back((f[0] + f[1]) * 0.5);
            }
        }
        let step = 1.0 / (200 * MS) as f32;
        for f in out.as_chunks_mut::<2>().0 {
            self.gate = if self.playing {
                (self.gate + step * 4.0).min(1.0)
            } else {
                (self.gate - step).max(0.0)
            };
            let g = self.gate * self.volume.next() * self.sleep.next();
            f[0] *= g;
            f[1] *= g;
        }
    }

    pub fn render(&mut self, out: &mut [f32]) {
        for chunk in out.chunks_mut(BLOCK * 2) {
            self.block(chunk);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::deck::Request;

    fn wav(dir: &Path, name: &str, frames: usize, f: impl Fn(usize) -> f32) -> PathBuf {
        let mut data = Vec::new();
        for i in 0..frames {
            let v = (f(i) * 32_000.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        out.extend_from_slice(&RATE.to_le_bytes());
        out.extend_from_slice(&(RATE * 4).to_le_bytes());
        out.extend_from_slice(b"\x04\0\x10\0data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        let path = dir.join(name);
        std::fs::write(&path, out).unwrap();
        path
    }

    fn sine(hz: f32, amp: f32) -> impl Fn(usize) -> f32 {
        move |i| (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * amp
    }

    fn deck(token: u64, path: &Path, at: f64) -> Deck {
        let d = Deck::open(
            Request {
                token,
                path: path.to_owned(),
                at,
                gain: None,
                loudness: Some(-14.0),
            },
            |_| {},
        );
        let started = Instant::now();
        while !d.ready(RATE as usize * 15) {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
        d
    }

    fn ready() -> Mixer {
        let mut m = Mixer {
            playing: true,
            gate: 1.0,
            ..Mixer::default()
        };
        m.volume.snap(1.0);
        m
    }

    fn run(m: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        m.render(&mut out);
        out.iter().step_by(2).copied().collect()
    }

    fn worst_jump(v: &[f32]) -> f32 {
        v.windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn split_tone_plays_without_a_gap() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut m = ready();
        m.normalize = false;
        m.load(deck(1, &dir.join("split-a.flac"), 0.0));
        m.stage(Some(deck(2, &dir.join("split-b.flac"), 0.0)));
        let out = run(&mut m, 140_000);
        assert_eq!(
            m.signals.pop_front(),
            Some(Signal::Advanced { from: 1, to: 2 })
        );
        let join = 60_000 * 160 / 147;
        let near = &out[join - 400..join + 700];
        let clean = &out[20_000..21_100];
        assert!(
            worst_jump(near) < worst_jump(clean) * 1.02,
            "{} {}",
            worst_jump(near),
            worst_jump(clean)
        );
        let quietest = near
            .windows(60)
            .map(|w| w.iter().fold(0f32, |a, v| a.max(v.abs())))
            .fold(1f32, f32::min);
        assert!(quietest > 0.3, "{quietest}");
    }

    #[test]
    fn a_failed_song_stays_until_its_error_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let b = wav(dir.path(), "b.wav", 48_000, sine(440.0, 0.5));
        for crossfade in [0.0, 2.0] {
            let mut m = ready();
            m.skip_silence = true;
            m.crossfade = crossfade;
            m.load(deck(1, &dir.path().join("nada.wav"), 0.0));
            m.stage(Some(deck(2, &b, 0.0)));
            run(&mut m, 4800);
            assert!(m.signals.is_empty());
            assert!(m
                .current
                .as_ref()
                .is_some_and(|d| d.token == 1 && d.failed()));
        }
    }

    #[test]
    fn finishing_without_next_stops_once() {
        let dir = tempfile::tempdir().unwrap();
        let a = wav(dir.path(), "a.wav", 4800, sine(440.0, 0.5));
        let mut m = ready();
        m.load(deck(7, &a, 0.0));
        let out = run(&mut m, 9600);
        assert_eq!(m.signals.len(), 1);
        assert_eq!(m.signals[0], Signal::Finished { token: 7 });
        assert!(out[5000..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn crossfade_starts_where_the_music_ends() {
        let dir = tempfile::tempdir().unwrap();
        let s = RATE as usize;
        let tone = sine(440.0, 0.5);
        let a = wav(dir.path(), "a.wav", s * 8, |i| {
            if i < s * 6 {
                tone(i)
            } else {
                0.0
            }
        });
        let high = sine(660.0, 0.5);
        let b = wav(dir.path(), "b.wav", s * 8, |i| {
            if i < s {
                0.0
            } else {
                high(i)
            }
        });
        for blend in [Blend::Linear, Blend::Smooth, Blend::Bass] {
            let mut m = ready();
            m.crossfade = 2.0;
            m.blend = blend;
            m.load(deck(1, &a, 0.0));
            m.stage(Some(deck(2, &b, 0.0)));
            run(&mut m, s * 39 / 10);
            assert!(m.signals.is_empty());
            let out = run(&mut m, s * 3);
            assert_eq!(
                m.signals.pop_front(),
                Some(Signal::Advanced { from: 1, to: 2 })
            );
            for w in out[..s * 2].chunks(s / 20) {
                let peak = w.iter().fold(0f32, |a, v| a.max(v.abs()));
                assert!(peak > 0.2, "{blend:?}: buraco {peak}");
            }
            assert!(worst_jump(&out) < 0.09, "{blend:?}");
            assert!((m.position() - 4.0).abs() < 0.2, "{}", m.position());
            assert!(m.leaving.is_empty());
        }
    }

    #[test]
    fn restaging_plays_the_latest_choice() {
        let dir = tempfile::tempdir().unwrap();
        let a = wav(dir.path(), "a.wav", 9600, sine(440.0, 0.5));
        let mut m = ready();
        m.load(deck(1, &a, 0.0));
        m.stage(Some(deck(2, &a, 0.0)));
        run(&mut m, 4800);
        m.stage(Some(deck(3, &a, 0.0)));
        run(&mut m, 9600);
        assert_eq!(
            m.signals.pop_front(),
            Some(Signal::Advanced { from: 1, to: 3 })
        );
    }

    #[test]
    fn seek_and_pause_do_not_click() {
        let dir = tempfile::tempdir().unwrap();
        let a = wav(dir.path(), "a.wav", RATE as usize * 10, sine(220.0, 0.8));
        let mut m = ready();
        m.load(deck(1, &a, 0.0));
        let mut out = run(&mut m, 4801);
        for i in 0..50 {
            m.seek(deck(1, &a, (i % 9) as f64 + 0.123));
        }
        out.extend(run(&mut m, 4801));
        assert!(
            (m.position() - (4.123 + 0.1)).abs() < 0.02,
            "{}",
            m.position()
        );
        m.playing = false;
        out.extend(run(&mut m, 12_000));
        assert!(m.silent());
        let held = m.position();
        run(&mut m, 4800);
        assert_eq!(m.position(), held);
        m.playing = true;
        out.extend(run(&mut m, 4800));
        assert!(worst_jump(&out) < 0.05, "{}", worst_jump(&out));
    }

    #[test]
    fn trailing_silence_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let s = RATE as usize;
        let tone = sine(440.0, 0.5);
        let a = wav(dir.path(), "a.wav", s * 5, |i| {
            if i < s {
                tone(i)
            } else {
                0.0
            }
        });
        let mut m = ready();
        m.skip_silence = true;
        m.load(deck(1, &a, 0.0));
        m.stage(Some(deck(2, &a, 0.0)));
        run(&mut m, s + 2000);
        assert_eq!(
            m.signals.pop_front(),
            Some(Signal::Advanced { from: 1, to: 2 })
        );
    }

    #[test]
    fn full_boost_never_clips() {
        let dir = tempfile::tempdir().unwrap();
        let a = wav(dir.path(), "a.wav", RATE as usize, sine(60.0, 0.95));
        let mut m = ready();
        m.set_eq([12.0; BANDS]);
        m.preamp.snap(crate::dsp::db(12.0));
        m.load(deck(1, &a, 0.0));
        let out = run(&mut m, RATE as usize);
        assert!(out.iter().all(|v| v.abs() <= 1.0));
    }

    #[test]
    fn quiet_songs_are_raised() {
        let dir = tempfile::tempdir().unwrap();
        let a = wav(dir.path(), "a.wav", RATE as usize, sine(440.0, 0.1));
        let mut m = ready();
        m.load(deck(1, &a, 0.0));
        if let Some(d) = &m.current {
            d.shared.set_loudness(-20.0);
        }
        let out = run(&mut m, 20_000);
        let peak = out[10_000..].iter().fold(0f32, |a, v| a.max(v.abs()));
        assert!(
            (peak - 0.1 * 0.976 * crate::dsp::db(6.0)).abs() < 0.01,
            "{peak}"
        );
    }
}
