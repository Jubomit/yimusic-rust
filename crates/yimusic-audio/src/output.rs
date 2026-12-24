use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, StreamConfig};

use crate::mixer::Mixer;
use crate::RATE;

const NULL_TICK: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub enum Output {
    Card {
        _stream: cpal::Stream,
        id: Option<String>,
        lost: Arc<AtomicBool>,
    },
    Null {
        stop: Arc<AtomicBool>,
    },
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Self::Null { stop } = self {
            stop.store(true, Ordering::Release);
        }
    }
}

fn id_of(d: &cpal::Device) -> Option<String> {
    d.id().ok().map(|i| i.to_string())
}

pub fn default_id() -> Option<String> {
    cpal::default_host()
        .default_output_device()
        .as_ref()
        .and_then(id_of)
}

pub fn devices() -> Vec<Device> {
    let main = default_id();
    let Ok(list) = cpal::default_host().output_devices() else {
        return Vec::new();
    };
    list.filter_map(|d| {
        let id = id_of(&d)?;
        let name = d.description().ok()?.name().to_owned();
        Some(Device {
            is_default: main.as_ref() == Some(&id),
            id,
            name,
        })
    })
    .collect()
}

fn pick(wanted: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let chosen = (!wanted.is_empty())
        .then(|| {
            host.output_devices()
                .ok()?
                .find(|d| id_of(d).as_deref() == Some(wanted))
        })
        .flatten();
    chosen.or_else(|| host.default_output_device())
}

fn fill(mixer: &Mutex<Mixer>, out: &mut [f32], muted: bool) {
    mixer.lock().unwrap_or_else(|e| e.into_inner()).render(out);
    if muted {
        out.fill(0.0);
    }
}

impl Output {
    pub fn open(mixer: &Arc<Mutex<Mixer>>, wanted: &str, muted: bool) -> Result<Self, String> {
        let device = pick(wanted).ok_or("nenhuma saída de áudio encontrada")?;
        let id = id_of(&device);
        let config = StreamConfig {
            channels: 2,
            sample_rate: RATE,
            buffer_size: BufferSize::Default,
        };
        let lost = Arc::new(AtomicBool::new(false));
        let (source, flag) = (Arc::clone(mixer), Arc::clone(&lost));
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |out, _| fill(&source, out, muted),
                move |e| match e.kind() {
                    ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
                    kind => {
                        tracing::warn!("saída de áudio: {kind:?}");
                        if matches!(
                            kind,
                            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
                        ) {
                            flag.store(true, Ordering::Release);
                        }
                    }
                },
                None,
            )
            .map_err(|e| format!("não foi possível abrir a saída de áudio ({:?})", e.kind()))?;
        stream
            .play()
            .map_err(|e| format!("não foi possível iniciar a saída de áudio ({:?})", e.kind()))?;
        Ok(Self::Card {
            _stream: stream,
            id,
            lost,
        })
    }

    pub fn null(mixer: &Arc<Mutex<Mixer>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (source, flag) = (Arc::clone(mixer), Arc::clone(&stop));
        std::thread::spawn(move || {
            let began = Instant::now();
            let mut done = 0u64;
            let mut buf = Vec::new();
            while !flag.load(Ordering::Acquire) {
                std::thread::sleep(NULL_TICK);
                let due = (began.elapsed().as_secs_f64() * f64::from(RATE)) as u64;
                buf.resize((due - done) as usize * 2, 0.0);
                fill(&source, &mut buf, true);
                done = due;
            }
        });
        Self::Null { stop }
    }

    pub fn lost(&self) -> bool {
        matches!(self, Self::Card { lost, .. } if lost.load(Ordering::Acquire))
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Card { id, .. } => id.as_deref(),
            Self::Null { .. } => None,
        }
    }
}
