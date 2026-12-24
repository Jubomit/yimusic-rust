#[cfg(panic = "abort")]
compile_error!("yimusic-audio precisa de panic = \"unwind\"");

mod deck;
pub mod decode;
mod dsp;
mod engine;
mod mixer;
mod mp4;
mod output;
mod resample;
mod spectrum;
mod stretch;

pub const RATE: u32 = 48_000;

pub use dsp::{BANDS, FREQUENCIES};
pub use engine::{Config, Engine, Event, Setting, Song, State};
pub use output::{devices, Device};
