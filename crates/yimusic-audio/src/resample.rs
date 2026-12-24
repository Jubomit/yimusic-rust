use std::f64::consts::PI;

const HALF_TAPS: usize = 32;
const KAISER_BETA: f64 = 9.0;
const PASSBAND: f64 = 0.95;
const MAX_DOWNSCALE: usize = 32;
const MAX_TABLE: usize = 1 << 23;

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..40 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

pub struct Resampler {
    up: usize,
    down: usize,
    half: usize,
    phases: Vec<f32>,
    input: Vec<f32>,
    primed: bool,
    pending: Vec<f32>,
    pos: usize,
    phase: usize,
    consumed: u64,
    produced: u64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Result<Option<Self>, String> {
        if from == to || from == 0 || to == 0 {
            return Ok(None);
        }
        let g = gcd(from as usize, to as usize);
        let (up, down) = (to as usize / g, from as usize / g);
        let scale = (up as f64 / down as f64).min(1.0);
        let half = (HALF_TAPS as f64 / scale).ceil() as usize;
        let cutoff = scale * PASSBAND;
        let taps = half * 2;
        if half > HALF_TAPS * MAX_DOWNSCALE || up * taps > MAX_TABLE {
            return Err(format!("taxa de amostragem não suportada: {from} Hz"));
        }
        let norm = bessel_i0(KAISER_BETA);
        let mut phases = vec![0f32; up * taps];
        for p in 0..up {
            let frac = p as f64 / up as f64;
            let row = &mut phases[p * taps..(p + 1) * taps];
            let mut acc = Vec::with_capacity(taps);
            for k in 0..taps {
                let x = k as f64 - (half as f64 - 1.0) - frac;
                let sinc = if x.abs() < 1e-9 {
                    cutoff
                } else {
                    (PI * x * cutoff).sin() / (PI * x)
                };
                let w = 1.0 - (x / half as f64).powi(2);
                let window = if w > 0.0 {
                    bessel_i0(KAISER_BETA * w.sqrt()) / norm
                } else {
                    0.0
                };
                acc.push(sinc * window);
            }
            let sum: f64 = acc.iter().sum();
            for (slot, v) in row.iter_mut().zip(acc) {
                *slot = (v / sum) as f32;
            }
        }
        Ok(Some(Self {
            up,
            down,
            half,
            phases,
            input: Vec::new(),
            primed: false,
            pending: Vec::new(),
            pos: 0,
            phase: 0,
            consumed: 0,
            produced: 0,
        }))
    }

    fn mirror(edge: [f32; 2], frame: &[f32]) -> [f32; 2] {
        [2.0 * edge[0] - frame[0], 2.0 * edge[1] - frame[1]]
    }

    fn prime(&mut self) {
        let edge = [self.pending[0], self.pending[1]];
        let frames = self.pending.len() / 2;
        for i in (1..self.half).rev() {
            let at = i.min(frames - 1) * 2;
            let m = Self::mirror(edge, &self.pending[at..at + 2]);
            self.input.extend_from_slice(&m);
        }
        self.input.append(&mut self.pending);
        self.primed = true;
    }

    fn run(&mut self, limit: Option<u64>, out: &mut Vec<f32>) {
        let taps = self.half * 2;
        let frames = self.input.len() / 2;
        while self.pos + taps <= frames && limit.is_none_or(|l| self.produced < l) {
            let row = &self.phases[self.phase * taps..(self.phase + 1) * taps];
            let window = &self.input[self.pos * 2..(self.pos + taps) * 2];
            let (mut l, mut r) = (0f32, 0f32);
            for (c, f) in row.iter().zip(window.as_chunks::<2>().0) {
                l += c * f[0];
                r += c * f[1];
            }
            out.push(l);
            out.push(r);
            self.produced += 1;
            self.phase += self.down;
            self.pos += self.phase / self.up;
            self.phase %= self.up;
        }
        let drop = self.pos.min(frames);
        self.input.drain(..drop * 2);
        self.pos -= drop;
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.consumed += input.len() as u64 / 2;
        if self.primed {
            self.input.extend_from_slice(input);
        } else {
            self.pending.extend_from_slice(input);
            if self.pending.len() / 2 < self.half {
                return;
            }
            self.prime();
        }
        self.run(None, out);
    }

    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if self.consumed == 0 {
            return;
        }
        if !self.primed {
            self.prime();
        }
        let frames = self.input.len() / 2;
        let edge = [
            self.input[(frames - 1) * 2],
            self.input[(frames - 1) * 2 + 1],
        ];
        let mut tail = Vec::with_capacity(self.half * 2);
        for i in 1..=self.half {
            let at = (frames - 1).saturating_sub(i) * 2;
            tail.extend_from_slice(&Self::mirror(edge, &self.input[at..at + 2]));
        }
        self.input.extend_from_slice(&tail);
        let total = (self.consumed * self.up as u64).div_ceil(self.down as u64);
        self.run(Some(total), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, hz: f64, from: usize, frames: usize) -> Vec<f32> {
        (from..from + frames)
            .flat_map(|i| {
                let v = (2.0 * PI * hz * i as f64 / rate).sin() as f32 * 0.5;
                [v, v]
            })
            .collect()
    }

    fn convert(from: u32, to: u32, input: &[f32], chunk: usize) -> Vec<f32> {
        let mut r = Resampler::new(from, to).unwrap().unwrap();
        let mut out = Vec::new();
        for c in input.chunks(chunk * 2) {
            r.process(c, &mut out);
        }
        r.finish(&mut out);
        out
    }

    #[test]
    fn length_and_shape_are_exact() {
        for (from, to) in [(44_100, 48_000), (96_000, 48_000), (22_050, 48_000)] {
            let n = from as usize;
            let out = convert(from, to, &tone(from as f64, 440.0, 0, n), 777);
            assert_eq!(out.len() / 2, to as usize);
            let want = tone(to as f64, 440.0, 0, to as usize);
            let worst = out
                .iter()
                .zip(&want)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert!(worst < 0.004, "{from}->{to}: {worst}");
        }
    }

    #[test]
    fn chunking_does_not_change_the_result() {
        let input = tone(44_100.0, 1000.0, 0, 5000);
        assert_eq!(
            convert(44_100, 48_000, &input, 1),
            convert(44_100, 48_000, &input, 5000)
        );
    }

    #[test]
    fn absurd_rates_are_refused_and_real_ones_accepted() {
        for rate in [u32::MAX, 4_294_944_000, 767_999] {
            assert!(Resampler::new(rate, 48_000).is_err(), "{rate}");
        }
        for rate in [
            8_000, 11_025, 44_100, 88_200, 176_400, 192_000, 352_800, 768_000,
        ] {
            assert!(Resampler::new(rate, 48_000).unwrap().is_some(), "{rate}");
        }
    }

    #[test]
    fn very_short_input_survives() {
        let out = convert(44_100, 48_000, &tone(44_100.0, 440.0, 0, 3), 3);
        assert_eq!(out.len() / 2, 4);
        assert!(out.iter().all(|v| v.is_finite()));
    }
}
