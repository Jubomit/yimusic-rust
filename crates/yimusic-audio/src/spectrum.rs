use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

use crate::RATE;

const SIZE: usize = 2048;
const BARS: usize = 32;
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;
const FLOOR_DB: f32 = -70.0;
const TILT_DB: f32 = 3.0;
const FALL: f32 = 0.82;

pub struct Analyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    held: [f32; BARS],
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(SIZE),
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())
                .collect(),
            held: [0.0; BARS],
        }
    }
}

impl Analyzer {
    pub fn bars(&mut self, samples: &[f32]) -> Vec<u8> {
        let mut input = self.fft.make_input_vec();
        let mut output = self.fft.make_output_vec();
        let from = samples.len().saturating_sub(SIZE);
        for ((slot, v), w) in input.iter_mut().zip(&samples[from..]).zip(&self.window) {
            *slot = v * w;
        }
        if self.fft.process(&mut input, &mut output).is_err() {
            return vec![0; BARS];
        }
        let edge = |i: usize| {
            let hz = LOW * (HIGH / LOW).powf(i as f32 / BARS as f32);
            hz * SIZE as f32 / RATE as f32
        };
        for (i, held) in self.held.iter_mut().enumerate() {
            let from = edge(i) as usize;
            let to = (edge(i + 1).ceil() as usize).clamp(from + 1, output.len());
            let peak = output[from.min(to - 1)..to]
                .iter()
                .map(|c| c.norm())
                .fold(0f32, f32::max)
                * 4.0
                / SIZE as f32;
            let octave = i as f32 / BARS as f32 * (HIGH / LOW).log2();
            let level = 20.0 * peak.max(1e-6).log10() + octave * TILT_DB - 12.0;
            let v = (1.0 - level / FLOOR_DB).clamp(0.0, 1.0);
            *held = v.max(*held * FALL);
        }
        self.held.iter().map(|v| (v * 255.0) as u8).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lights_its_bar() {
        let tone: Vec<f32> = (0..SIZE)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / RATE as f32).sin())
            .collect();
        let bars = Analyzer::default().bars(&tone);
        let top = (0..BARS).max_by_key(|i| bars[*i]).unwrap();
        assert_eq!(bars.len(), BARS);
        assert!((16..=18).contains(&top), "{top}");
        assert!(Analyzer::default().bars(&[]).iter().all(|b| *b == 0));
    }
}
