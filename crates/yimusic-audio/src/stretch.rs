const SEQUENCE: usize = 1920;
const OVERLAP: usize = 384;
const SEARCH: usize = 720;
const SEARCH_STEP: usize = 2;
const HOP: usize = SEQUENCE - OVERLAP;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Direct,
    Pitch,
    Tempo,
}

pub struct Stretch {
    input: Vec<f32>,
    head: usize,
    ready: Vec<f32>,
    ready_at: usize,
    tail: Vec<f32>,
    frac: f64,
    mode: Mode,
}

impl Default for Stretch {
    fn default() -> Self {
        Self {
            input: Vec::new(),
            head: 0,
            ready: Vec::new(),
            ready_at: 0,
            tail: Vec::new(),
            frac: 0.0,
            mode: Mode::Direct,
        }
    }
}

fn best_offset(input: &[f32], tail: &[f32]) -> usize {
    let mut best = (f32::MIN, 0);
    for k in (0..SEARCH).step_by(SEARCH_STEP) {
        let window = &input[k * 2..(k + OVERLAP) * 2];
        let (mut corr, mut energy) = (0f32, 1e-9f32);
        for (a, b) in window.iter().zip(tail) {
            corr += a * b;
            energy += a * a;
        }
        let score = corr / energy.sqrt();
        if score > best.0 {
            best = (score, k);
        }
    }
    best.1
}

impl Stretch {
    fn buffered(&self) -> usize {
        self.input.len() / 2 - self.head
    }

    pub fn held(&self) -> usize {
        self.buffered() + (self.ready.len() / 2 - self.ready_at)
    }

    fn compact(&mut self) {
        if self.head > 0 {
            self.input.drain(..self.head * 2);
            self.head = 0;
        }
    }

    fn fill(&mut self, want: usize, pull: &mut dyn FnMut(&mut [f32]) -> usize) {
        let have = self.buffered();
        if have >= want {
            return;
        }
        self.compact();
        let start = self.input.len();
        self.input.resize(want * 2, 0.0);
        let got = pull(&mut self.input[start..]);
        self.input.truncate(start + got * 2);
    }

    fn splice(&mut self, from: usize, frames: usize) {
        let base = (self.head + from) * 2;
        let blend = if self.tail.is_empty() {
            0
        } else {
            OVERLAP.min(frames)
        };
        for i in 0..blend {
            let g = (i as f32 + 0.5) / OVERLAP as f32;
            for c in 0..2 {
                let old = self.tail[i * 2 + c];
                let new = self.input[base + i * 2 + c];
                self.ready.push(old * (1.0 - g) + new * g);
            }
        }
        self.ready
            .extend_from_slice(&self.input[base + blend * 2..base + frames * 2]);
        self.tail.clear();
    }

    fn sequence(&mut self, rate: f64, ended: bool) -> bool {
        self.ready.clear();
        self.ready_at = 0;
        let have = self.buffered();
        if have < SEQUENCE + SEARCH {
            if !ended || have == 0 {
                return false;
            }
            self.splice(0, have);
            self.input.clear();
            self.head = 0;
            return true;
        }
        let offset = if self.tail.is_empty() {
            0
        } else {
            best_offset(&self.input[self.head * 2..], &self.tail)
        };
        self.splice(offset, HOP);
        let at = (self.head + offset + HOP) * 2;
        self.tail
            .extend_from_slice(&self.input[at..at + OVERLAP * 2]);
        let step = HOP as f64 * rate + self.frac;
        self.frac = step.fract();
        self.head += (step as usize).min(have);
        true
    }

    fn switch(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        if self.mode == Mode::Tempo {
            self.ready.drain(..self.ready_at * 2);
            self.ready_at = 0;
            let rest = self.buffered();
            if !self.tail.is_empty() && rest >= OVERLAP {
                self.splice(0, OVERLAP);
                self.head += OVERLAP;
            }
            self.tail.clear();
        }
        self.frac = 0.0;
        self.mode = mode;
    }

    fn drain_ready(&mut self, out: &mut [f32]) -> usize {
        let n = (self.ready.len() / 2 - self.ready_at).min(out.len() / 2);
        out[..n * 2].copy_from_slice(&self.ready[self.ready_at * 2..(self.ready_at + n) * 2]);
        self.ready_at += n;
        n
    }

    pub fn render(
        &mut self,
        out: &mut [f32],
        rate: f64,
        keep_pitch: bool,
        ended: bool,
        pull: &mut dyn FnMut(&mut [f32]) -> usize,
    ) -> usize {
        let mode = if (rate - 1.0).abs() < 1e-6 {
            Mode::Direct
        } else if keep_pitch {
            Mode::Tempo
        } else {
            Mode::Pitch
        };
        self.switch(mode);
        let want = out.len() / 2;
        let mut done = self.drain_ready(out);
        match mode {
            Mode::Direct => {
                let held = self.buffered().min(want - done);
                if held > 0 {
                    let from = self.head * 2;
                    out[done * 2..(done + held) * 2]
                        .copy_from_slice(&self.input[from..from + held * 2]);
                    self.head += held;
                    done += held;
                }
                if done < want {
                    self.input.clear();
                    self.head = 0;
                    done += pull(&mut out[done * 2..]);
                }
            }
            Mode::Pitch => {
                let need = ((want - done) as f64 * rate + self.frac).ceil() as usize + 3;
                self.fill(need, pull);
                let have = self.buffered();
                while done < want {
                    let at = self.frac as usize;
                    let last = have.saturating_sub(1);
                    if at >= have || (!ended && at + 2 > last) {
                        break;
                    }
                    let t = (self.frac - at as f64) as f32;
                    for c in 0..2 {
                        let s = |i: usize| self.input[(self.head + i.min(last)) * 2 + c];
                        let (p0, p1, p2, p3) =
                            (s(at.saturating_sub(1)), s(at), s(at + 1), s(at + 2));
                        let a = 0.5 * (3.0 * (p1 - p2) + p3 - p0);
                        let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
                        let d = 0.5 * (p2 - p0);
                        out[done * 2 + c] = ((a * t + b) * t + d) * t + p1;
                    }
                    self.frac += rate;
                    done += 1;
                }
                let used = (self.frac as usize).saturating_sub(1).min(have);
                self.head += used;
                self.frac -= used as f64;
                if ended && done < want {
                    self.input.clear();
                    self.head = 0;
                    self.frac = 0.0;
                }
            }
            Mode::Tempo => {
                while done < want {
                    let hop = (HOP as f64 * rate).ceil() as usize + 1;
                    self.fill((SEQUENCE + SEARCH).max(hop), pull);
                    if !self.sequence(rate, ended) {
                        break;
                    }
                    done += self.drain_ready(&mut out[done * 2..]);
                }
            }
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: f64, keep: bool, frames: usize) -> Vec<f32> {
        let input: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let v = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.5;
                [v, v]
            })
            .collect();
        let mut at = 0;
        let mut s = Stretch::default();
        let mut all = Vec::new();
        let mut buf = vec![0f32; 960];
        loop {
            let ended = at >= input.len();
            let n = s.render(&mut buf, rate, keep, ended, &mut |o| {
                let n = o.len().min(input.len() - at);
                o[..n].copy_from_slice(&input[at..at + n]);
                at += n;
                n / 2
            });
            all.extend(buf[..n * 2].iter().step_by(2));
            if n == 0 && ended {
                assert_eq!(s.held(), 0, "{rate} {keep}");
                return all;
            }
        }
    }

    fn pitch(samples: &[f32]) -> f64 {
        let mid = &samples[4800..samples.len() - 4800];
        let ups = mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        ups as f64 * 48_000.0 / mid.len() as f64
    }

    #[test]
    fn tempo_keeps_pitch_and_changes_length() {
        for rate in [0.5, 0.75, 1.25, 2.0] {
            let out = run(rate, true, 96_000);
            let want = 96_000.0 / rate;
            assert!(
                (out.len() as f64 - want).abs() < 3000.0,
                "{rate}: {}",
                out.len()
            );
            assert!((pitch(&out) - 440.0).abs() < 6.0, "{rate}: {}", pitch(&out));
            let jump = out
                .windows(2)
                .map(|w| (w[0] - w[1]).abs())
                .fold(0f32, f32::max);
            assert!(jump < 0.06, "{rate}: salto {jump}");
        }
    }

    #[test]
    fn varispeed_shifts_pitch() {
        for rate in [0.5, 1.5, 2.0] {
            let out = run(rate, false, 96_000);
            assert!((out.len() as f64 - 96_000.0 / rate).abs() < 4.0, "{rate}");
            assert!(
                (pitch(&out) - 440.0 * rate).abs() < 6.0,
                "{rate}: {}",
                pitch(&out)
            );
        }
    }

    #[test]
    fn normal_speed_is_untouched() {
        let out = run(1.0, true, 5000);
        assert_eq!(out.len(), 5000);
        assert_eq!(
            out[1],
            (std::f32::consts::TAU * 440.0 / 48_000.0).sin() * 0.5
        );
    }
}
