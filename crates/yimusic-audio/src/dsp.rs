use std::f32::consts::TAU;

use crate::RATE;

pub const BANDS: usize = 10;
pub const FREQUENCIES: [f32; BANDS] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0,
];
const Q: f32 = 1.41;
const GAIN_STEP: f32 = 0.5;
const EQ_BLOCK: usize = 64;
const LOOKAHEAD: usize = 96;

pub fn db(v: f32) -> f32 {
    10f32.powf(v / 20.0)
}

pub struct Glide {
    pub value: f32,
    pub target: f32,
    step: f32,
}

impl Glide {
    pub fn new(value: f32, ms: f32) -> Self {
        Self {
            value,
            target: value,
            step: 1.0 - (-1.0 / (ms * 0.001 * RATE as f32)).exp(),
        }
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        let gap = self.target - self.value;
        if gap.abs() < 1e-5 {
            self.value = self.target;
        } else {
            self.value += gap * self.step;
        }
        self.value
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    c: [f32; 5],
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn tune(&mut self, hz: f32, gain: f32) {
        let a = 10f32.powf(gain / 40.0);
        let w = TAU * hz / RATE as f32;
        let alpha = w.sin() / (2.0 * Q);
        let a0 = 1.0 + alpha / a;
        self.c = [
            (1.0 + alpha * a) / a0,
            -2.0 * w.cos() / a0,
            (1.0 - alpha * a) / a0,
            -2.0 * w.cos() / a0,
            (1.0 - alpha / a) / a0,
        ];
    }

    #[inline]
    fn run(&mut self, ch: usize, x: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.c;
        let z = &mut self.z[ch];
        let y = b0 * x + z[0];
        z[0] = b1 * x - a1 * y + z[1];
        z[1] = b2 * x - a2 * y;
        y
    }
}

pub struct Equalizer {
    bands: [Biquad; BANDS],
    gains: [f32; BANDS],
    pub target: [f32; BANDS],
}

impl Default for Equalizer {
    fn default() -> Self {
        Self {
            bands: [Biquad::default(); BANDS],
            gains: [0.0; BANDS],
            target: [0.0; BANDS],
        }
    }
}

impl Equalizer {
    pub fn run(&mut self, buf: &mut [f32]) {
        for block in buf.chunks_mut(EQ_BLOCK * 2) {
            for (i, hz) in FREQUENCIES.into_iter().enumerate() {
                let gap = self.target[i] - self.gains[i];
                if gap != 0.0 {
                    self.gains[i] += gap.clamp(-GAIN_STEP, GAIN_STEP);
                    self.bands[i].tune(hz, self.gains[i]);
                }
                if self.gains[i] == 0.0 {
                    self.bands[i].z = [[0.0; 2]; 2];
                    continue;
                }
                for f in block.as_chunks_mut::<2>().0 {
                    f[0] = self.bands[i].run(0, f[0]);
                    f[1] = self.bands[i].run(1, f[1]);
                }
            }
        }
    }
}

pub struct Compressor {
    pub on: bool,
    env: f32,
    attack: f32,
    release: f32,
}

impl Default for Compressor {
    fn default() -> Self {
        let coef = |ms: f32| (-1.0 / (ms * 0.001 * RATE as f32)).exp();
        Self {
            on: false,
            env: 0.0,
            attack: coef(5.0),
            release: coef(250.0),
        }
    }
}

impl Compressor {
    const THRESHOLD: f32 = -24.0;
    const RATIO: f32 = 3.0;
    const KNEE: f32 = 12.0;
    const MAKEUP: f32 = 4.0;

    fn reduction(level: f32) -> f32 {
        let over = level - Self::THRESHOLD;
        let slope = 1.0 / Self::RATIO - 1.0;
        if over <= -Self::KNEE / 2.0 {
            0.0
        } else if over >= Self::KNEE / 2.0 {
            over * slope
        } else {
            slope * (over + Self::KNEE / 2.0).powi(2) / (2.0 * Self::KNEE)
        }
    }

    pub fn run(&mut self, buf: &mut [f32]) {
        if !self.on && self.env.abs() < 0.01 {
            self.env = 0.0;
            return;
        }
        for f in buf.as_chunks_mut::<2>().0 {
            let want = if self.on {
                let peak = f[0].abs().max(f[1].abs()).max(1e-6);
                Self::reduction(20.0 * peak.log10()) + Self::MAKEUP
            } else {
                0.0
            };
            let k = if want < self.env {
                self.attack
            } else {
                self.release
            };
            self.env = want + (self.env - want) * k;
            let g = db(self.env);
            f[0] *= g;
            f[1] *= g;
        }
    }
}

pub struct Limiter {
    delay: [[f32; 2]; LOOKAHEAD],
    needed: [f32; LOOKAHEAD],
    at: usize,
    gain: f32,
    release: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            delay: [[0.0; 2]; LOOKAHEAD],
            needed: [1.0; LOOKAHEAD],
            at: 0,
            gain: 1.0,
            release: 1.0 - (-1.0 / (0.08 * RATE as f32)).exp(),
        }
    }
}

impl Limiter {
    pub fn run(&mut self, buf: &mut [f32]) {
        for f in buf.as_chunks_mut::<2>().0 {
            let peak = f[0].abs().max(f[1].abs());
            let need = if peak > 1.0 { 1.0 / peak } else { 1.0 };
            let out = std::mem::replace(&mut self.delay[self.at], [f[0], f[1]]);
            let leaving = std::mem::replace(&mut self.needed[self.at], need);
            self.at = (self.at + 1) % LOOKAHEAD;
            if need < 1.0 || self.gain < 1.0 || leaving < 1.0 {
                let mut slope = 0f32;
                let mut floor = leaving;
                for i in 0..LOOKAHEAD {
                    let n = self.needed[(self.at + i) % LOOKAHEAD];
                    if n < self.gain {
                        slope = slope.max((self.gain - n) / (i + 1) as f32);
                    }
                    floor = floor.min(n);
                }
                if slope > 0.0 {
                    self.gain -= slope;
                } else if floor > self.gain {
                    self.gain += (floor - self.gain) * self.release;
                    if self.gain > 0.9999 && floor == 1.0 {
                        self.gain = 1.0;
                    }
                }
                self.gain = self.gain.min(leaving);
            }
            f[0] = (out[0] * self.gain).clamp(-1.0, 1.0);
            f[1] = (out[1] * self.gain).clamp(-1.0, 1.0);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Split {
    z: [f32; 2],
}

impl Split {
    #[inline]
    pub fn low(&mut self, ch: usize, x: f32) -> f32 {
        const K: f32 = 0.0258;
        self.z[ch] += K * (x - self.z[ch]);
        self.z[ch]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amp: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (TAU * hz * i as f32 / RATE as f32).sin() * amp;
                [v, v]
            })
            .collect()
    }

    fn peak(b: &[f32]) -> f32 {
        b.iter().fold(0f32, |m, v| m.max(v.abs()))
    }

    #[test]
    fn flat_equalizer_does_not_touch_samples() {
        let input = tone(440.0, 0.7, 4800);
        let mut out = input.clone();
        Equalizer::default().run(&mut out);
        assert_eq!(input, out);
    }

    #[test]
    fn each_band_boosts_its_frequency() {
        for (i, hz) in FREQUENCIES.iter().enumerate() {
            let mut eq = Equalizer::default();
            eq.target[i] = 12.0;
            let mut b = tone(*hz, 0.1, 48_000);
            eq.run(&mut b);
            let half = &b[48_000..];
            let rms = (half.iter().map(|v| v * v).sum::<f32>() / half.len() as f32).sqrt();
            let gain = 20.0 * (rms / (0.1 * std::f32::consts::FRAC_1_SQRT_2)).log10();
            assert!((gain - 12.0).abs() < 0.5, "{hz}: {gain}");
        }
    }

    #[test]
    fn limiter_never_clips_and_is_transparent_below_one() {
        let input = tone(440.0, 0.99, 9600);
        let mut b = input.clone();
        Limiter::default().run(&mut b);
        assert_eq!(b[LOOKAHEAD * 2..], input[..input.len() - LOOKAHEAD * 2]);
        let mut loud = tone(97.0, 6.0, 48_000);
        Limiter::default().run(&mut loud);
        assert!(peak(&loud) <= 1.0);
        let frames = loud.as_chunks::<2>().0;
        let jump = frames
            .windows(2)
            .map(|w| (w[0][0] - w[1][0]).abs())
            .fold(0f32, f32::max);
        assert!(jump < 0.08, "{jump}");
    }

    #[test]
    fn compressor_narrows_the_range() {
        let level = |amp: f32| {
            let mut c = Compressor {
                on: true,
                ..Compressor::default()
            };
            let mut b = tone(440.0, amp, 48_000);
            c.run(&mut b);
            20.0 * peak(&b[72_000..]).log10()
        };
        let range = level(1.0) - level(0.05);
        assert!((8.0..22.0).contains(&range), "{range}");
        let input = tone(440.0, 0.9, 4800);
        let mut off = input.clone();
        Compressor::default().run(&mut off);
        assert_eq!(input, off);
    }
}
