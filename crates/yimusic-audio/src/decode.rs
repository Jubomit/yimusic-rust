use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{
    MetadataContainer, MetadataOptions, MetadataRevision, StandardTag, StandardVisualKey,
};
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::mp4;

pub const EXTENSIONS: [&str; 10] = [
    "mp3", "flac", "m4a", "mp4", "aac", "ogg", "oga", "opus", "webm", "wav",
];
const MAX_BAD_PACKETS: u32 = 64;
const PREROLL: f64 = 0.12;
const OPUS_RATE: u32 = 48_000;
const OPUS_MAX_FRAMES: usize = 5760;

enum Codec {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(Box<rusty_opus::OpusDecoder>, usize),
}

pub struct Source {
    format: Box<dyn FormatReader>,
    codec: Codec,
    track_id: u32,
    time_base: Option<TimeBase>,
    pub rate: u32,
    pub frames: Option<u64>,
    skip: u64,
    left: Option<u64>,
    align: Option<f64>,
    grid: Option<u64>,
    scratch: Vec<f32>,
    bad: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub lyrics: String,
    pub gain: Option<f64>,
    pub picture: Option<Vec<u8>>,
    pub duration: f64,
}

impl Tags {
    fn read(&mut self, found: &MetadataContainer) {
        for tag in &found.tags {
            let (slot, value) = match &tag.std {
                Some(StandardTag::TrackTitle(v)) => (&mut self.title, v),
                Some(StandardTag::Artist(v)) => (&mut self.artist, v),
                Some(StandardTag::Album(v)) => (&mut self.album, v),
                Some(StandardTag::Genre(v)) => (&mut self.genre, v),
                Some(StandardTag::Lyrics(v)) => (&mut self.lyrics, v),
                Some(StandardTag::ReplayGainTrackGain(v)) => {
                    self.gain = self.gain.or_else(|| parse_gain(v));
                    continue;
                }
                _ => continue,
            };
            if slot.is_empty() {
                slot.push_str(value);
            }
        }
        if self.picture.is_none() {
            let front =
                |v: &&symphonia::core::meta::Visual| v.usage == Some(StandardVisualKey::FrontCover);
            let visuals = &found.visuals;
            let best = visuals.iter().find(front).or_else(|| visuals.first());
            self.picture = best.map(|v| v.data.to_vec());
        }
    }

    fn revision(&mut self, found: &MetadataRevision) {
        self.read(&found.media);
        for track in &found.per_track {
            self.read(&track.metadata);
        }
    }
}

fn parse_gain(raw: &str) -> Option<f64> {
    let number: String = raw
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .collect();
    number
        .parse::<f64>()
        .ok()
        .filter(|g| g.is_finite() && g.abs() <= 60.0)
}

fn describe(e: &Error) -> String {
    match e {
        Error::IoError(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            "arquivo incompleto".into()
        }
        Error::IoError(_) => "falha ao ler o arquivo".into(),
        Error::Unsupported(_) => "formato não suportado".into(),
        _ => "arquivo danificado ou não suportado".into(),
    }
}

fn to_stereo(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    match channels {
        0 => {}
        1 => out.extend(input.iter().flat_map(|v| [*v, *v])),
        2 => out.extend_from_slice(input),
        n => {
            let extra = 0.5 / (n - 2) as f32;
            for f in input.chunks_exact(n) {
                let rest: f32 = f[2..].iter().sum::<f32>() * extra;
                out.push(f[0] * 0.7 + rest);
                out.push(f[1] * 0.7 + rest);
            }
        }
    }
}

impl Source {
    pub fn open(path: &Path, at: f64) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "arquivo não encontrado".to_owned(),
            _ => "falha ao abrir o arquivo".to_owned(),
        })?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut hint = Hint::new();
        hint.with_extension(&ext);
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                MediaSourceStream::new(Box::new(file), Default::default()),
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| describe(&e))?;
        let track = format
            .default_track(TrackType::Audio)
            .or_else(|| format.first_track(TrackType::Audio))
            .ok_or("sem faixa de áudio")?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or("formato não suportado")?
            .clone();
        let (track_id, time_base, track_delay) = (track.id, track.time_base, track.delay);
        let opus = params.codec == CODEC_ID_OPUS;
        let rate = if opus {
            OPUS_RATE
        } else {
            params
                .sample_rate
                .filter(|rate| *rate > 0)
                .ok_or("taxa de amostragem desconhecida")?
        };
        let declared = match (track.num_frames, track.duration, time_base) {
            (Some(n), _, _) if !opus || time_base.is_some() => Some(n),
            (_, Some(d), Some(tb)) => tb
                .calc_time(Timestamp::new(d.get() as i64))
                .map(|t| (t.as_secs_f64() * f64::from(rate)).round() as u64),
            _ => None,
        };
        let head = params.extra_data.as_deref().unwrap_or(&[]);
        let codec = if opus {
            let channels = head.get(9).map_or(2, |c| usize::from(*c)).clamp(1, 2);
            let dec = rusty_opus::OpusDecoder::new(OPUS_RATE as i32, channels)
                .map_err(|_| "formato não suportado".to_owned())?;
            Codec::Opus(Box::new(dec), channels)
        } else {
            Codec::Symphonia(
                symphonia::default::get_codecs()
                    .make_audio_decoder(&params, &AudioDecoderOptions::default())
                    .map_err(|e| describe(&e))?,
            )
        };
        let mut skip = 0;
        let mut frames = declared;
        let mut left = None;
        let mut grid = None;
        if matches!(ext.as_str(), "m4a" | "mp4") {
            let trim = mp4::trim(path, rate);
            skip = trim.start;
            left = trim.frames;
            frames = trim
                .frames
                .or(declared.map(|d| d.saturating_sub(trim.start)));
        } else if opus {
            skip = head
                .get(10..12)
                .map_or(0, |b| u64::from(u16::from_le_bytes([b[0], b[1]])));
            if track_delay.is_some() {
                frames = declared.map(|d| d.saturating_sub(skip));
            } else {
                grid = Some(skip);
            }
        }
        if frames.is_none() {
            let info = format.media_info();
            frames = info
                .duration
                .zip(info.time_base)
                .and_then(|(d, tb)| tb.calc_time(Timestamp::new(d.get() as i64)))
                .map(|t| (t.as_secs_f64() * f64::from(rate)).round() as u64);
        }
        let mut source = Self {
            format,
            codec,
            track_id,
            time_base,
            rate,
            frames,
            skip,
            left,
            align: None,
            grid,
            scratch: Vec::new(),
            bad: 0,
        };
        if at > 0.0 {
            source.seek(at)?;
        }
        Ok(source)
    }

    fn seek(&mut self, at: f64) -> Result<(), String> {
        let target = (at * f64::from(self.rate)).round() as u64;
        if let Some(left) = self.left.as_mut() {
            *left = left.saturating_sub(target);
        }
        if at <= PREROLL * 2.0 {
            self.skip += target;
            return Ok(());
        }
        let offset = if self.grid.is_some() { 0 } else { self.skip };
        let media = at + offset as f64 / f64::from(self.rate);
        let sought = Time::try_from_secs_f64(media - PREROLL).and_then(|time| {
            self.format
                .seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time,
                        track_id: Some(self.track_id),
                    },
                )
                .ok()
        });
        if sought.is_none() {
            return Err("não foi possível avançar nesta faixa".into());
        }
        match &mut self.codec {
            Codec::Symphonia(d) => d.reset(),
            Codec::Opus(d, channels) => {
                if let Ok(fresh) = rusty_opus::OpusDecoder::new(OPUS_RATE as i32, *channels) {
                    **d = fresh;
                }
            }
        }
        self.skip = 0;
        self.align = Some(media);
        Ok(())
    }

    pub fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        out.clear();
        loop {
            if self.left == Some(0) {
                return Ok(false);
            }
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(Error::ResetRequired) => return Ok(false),
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false)
                }
                Err(e) => return Err(describe(&e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let ok = match &mut self.codec {
                Codec::Symphonia(d) => match d.decode(&packet) {
                    Ok(audio) => {
                        let channels = audio.num_planes();
                        self.scratch.clear();
                        audio.copy_to_vec_interleaved(&mut self.scratch);
                        to_stereo(&self.scratch, channels, out);
                        true
                    }
                    Err(Error::DecodeError(_) | Error::IoError(_)) => false,
                    Err(e) => return Err(describe(&e)),
                },
                Codec::Opus(d, channels) => {
                    self.scratch.resize(OPUS_MAX_FRAMES * *channels, 0.0);
                    match d.decode(&packet.data, OPUS_MAX_FRAMES, &mut self.scratch) {
                        Ok(n) => {
                            let from = (packet.trim_start.get() as usize).min(n);
                            let to = n.saturating_sub(packet.trim_end.get() as usize).max(from);
                            to_stereo(
                                &self.scratch[from * *channels..to * *channels],
                                *channels,
                                out,
                            );
                            true
                        }
                        Err(_) => false,
                    }
                }
            };
            if !ok {
                self.bad += 1;
                if self.bad > MAX_BAD_PACKETS {
                    return Err("arquivo danificado ou não suportado".into());
                }
                continue;
            }
            self.bad = 0;
            let frames = out.len() as u64 / 2;
            if frames == 0 {
                continue;
            }
            let rate = f64::from(self.rate);
            let secs = |ts| {
                self.time_base
                    .and_then(|tb| tb.calc_time(ts))
                    .map(|t| t.as_secs_f64())
            };
            if let Some(want) = self.align.take() {
                let mut pts = secs(packet.pts).unwrap_or(want) * rate;
                if let Some(delay) = self.grid {
                    let index = ((pts + delay as f64) / frames as f64).round();
                    pts = index * frames as f64 - delay as f64;
                }
                self.skip = (want * rate - pts).max(0.0).round() as u64;
            }
            if self.grid.is_some() {
                let span = Timestamp::new(packet.dur.get() as i64);
                if let Some(valid) = secs(span).map(|s| (s * rate).round() as u64) {
                    if valid > 0 && valid + self.rate as u64 / 500 < frames {
                        out.truncate(valid as usize * 2);
                    }
                }
            }
            let frames = out.len() as u64 / 2;
            let drop = self.skip.min(frames);
            self.skip -= drop;
            out.drain(..drop as usize * 2);
            if let Some(left) = self.left.as_mut() {
                let keep = (*left).min(out.len() as u64 / 2);
                *left -= keep;
                out.truncate(keep as usize * 2);
            }
            if !out.is_empty() {
                return Ok(true);
            }
        }
    }
}

pub fn tags(path: &Path) -> Result<Tags, String> {
    let mut source = Source::open(path, 0.0)?;
    let mut tags = Tags {
        duration: source
            .frames
            .map_or(0.0, |f| f as f64 / f64::from(source.rate)),
        ..Tags::default()
    };
    let mut log = source.format.metadata();
    loop {
        if let Some(found) = log.current() {
            tags.revision(found);
        }
        if log.pop().is_none() {
            break;
        }
    }
    Ok(tags)
}

pub fn loudness(path: &Path, cancelled: impl Fn() -> bool) -> Option<f64> {
    let mut source = Source::open(path, 0.0).ok()?;
    let mut meter = ebur128::EbuR128::new(2, source.rate, ebur128::Mode::I).ok()?;
    let mut buf = Vec::new();
    while source.read(&mut buf).ok()? {
        if cancelled() {
            return None;
        }
        meter.add_frames_f32(&buf).ok()?;
    }
    meter.loudness_global().ok().filter(|l| l.is_finite())
}
