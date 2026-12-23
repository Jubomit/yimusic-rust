use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::{imageops::FilterType, ImageReader, Limits};
use thiserror::Error;

const HUE_BUCKETS: usize = 24;
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// PFN-04: capa de playlist/álbum não precisa de 4096² para extrair cores.
const MAX_SIDE: u32 = 1600;
const LOCAL_SIDE: u32 = 6000;
const CACHE_MAX: usize = 200;
const NEUTRAL: (&str, &str) = ("#a0a0a0", "#707070");

pub use yimusic_types::is_hex_color;

#[derive(Debug, Error, Clone)]
pub enum CoverError {
    #[error("capa inválida")]
    InvalidUrl,
    #[error("{0}")]
    Fetch(String),
    #[error("capa grande demais")]
    TooLarge,
    #[error("imagem da capa inválida")]
    Decode,
    #[error("cliente HTTP: {0}")]
    Http(String),
}

pub fn is_cover_url(url: &str) -> bool {
    if url.len() > 2048 {
        return false;
    }
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
    {
        return false;
    }
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    let numbered = |prefix: &str, rest: &str| {
        host.strip_prefix(prefix)
            .and_then(|h| h.split_once('.'))
            .is_some_and(|(n, tail)| {
                n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() && tail == rest
            })
    };
    numbered("lh", "googleusercontent.com")
        || numbered("lh", "ggpht.com")
        || numbered("yt", "googleusercontent.com")
        || numbered("yt", "ggpht.com")
        || host == "i.ytimg.com"
        || numbered("i", "ytimg.com")
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0 + 360.0) % 360.0, s, l)
}

fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let hex = |v: f64| format!("{:02x}", ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8);
    format!("#{}{}{}", hex(r), hex(g), hex(b))
}

fn hue_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    if d > 180.0 {
        360.0 - d
    } else {
        d
    }
}

pub fn dominant_colors(rgba: &[u8]) -> (String, String) {
    #[derive(Default, Clone, Copy)]
    struct Bucket {
        w: f64,
        x: f64,
        y: f64,
        s: f64,
    }
    let mut buckets = [Bucket::default(); HUE_BUCKETS];
    let mut total = 0.0;
    for px in rgba.as_chunks::<4>().0 {
        if px[3] < 128 {
            continue;
        }
        let (h, s, l) = rgb_to_hsl(px[0], px[1], px[2]);
        if s < 0.2 || !(0.12..=0.92).contains(&l) {
            continue;
        }
        let w = s * (1.0 - (2.0 * l - 1.0).abs());
        let bk = &mut buckets[(h / (360.0 / HUE_BUCKETS as f64)) as usize % HUE_BUCKETS];
        let rad = h.to_radians();
        bk.w += w;
        bk.x += rad.cos() * w;
        bk.y += rad.sin() * w;
        bk.s += s * w;
        total += w;
    }
    if total < 0.5 {
        return (NEUTRAL.0.into(), NEUTRAL.1.into());
    }
    let hue_of = |b: &Bucket| (b.y.atan2(b.x).to_degrees() + 360.0) % 360.0;
    let mut ranked: Vec<Bucket> = buckets.into_iter().filter(|b| b.w > 0.0).collect();
    ranked.sort_by(|a, b| b.w.total_cmp(&a.w));
    let first = ranked[0];
    let h1 = hue_of(&first);
    let s1 = (first.s / first.w).clamp(0.55, 0.9);
    let second = ranked[1..]
        .iter()
        .find(|b| hue_distance(hue_of(b), h1) >= 45.0 && b.w >= first.w * 0.25);
    let (h2, s2) = match second {
        Some(b) => (hue_of(b), (b.s / b.w).clamp(0.5, 0.85)),
        None => ((h1 + 35.0) % 360.0, s1 * 0.9),
    };
    (hsl_to_hex(h1, s1, 0.55), hsl_to_hex(h2, s2, 0.45))
}

fn decode_limited(bytes: &[u8], side: u32) -> Result<image::DynamicImage, CoverError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| CoverError::Decode)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(u64::from(side) * u64::from(side) * 4);
    reader.limits(limits);
    reader.decode().map_err(|_| CoverError::Decode)
}

fn colors_of(img: &image::DynamicImage) -> (String, String) {
    let small = img.resize_exact(32, 32, FilterType::Triangle).to_rgba8();
    dominant_colors(small.as_raw())
}

pub fn colors_from_bytes(bytes: &[u8]) -> Result<(String, String), CoverError> {
    Ok(colors_of(&decode_limited(bytes, MAX_SIDE)?))
}

pub fn offline_cover_jpeg(bytes: &[u8]) -> Result<(Vec<u8>, (String, String)), CoverError> {
    square_jpeg(decode_limited(bytes, MAX_SIDE)?)
}

pub fn local_cover_jpeg(bytes: &[u8]) -> Result<(Vec<u8>, (String, String)), CoverError> {
    let img = decode_limited(bytes, LOCAL_SIDE)?;
    let side = img.width().min(img.height());
    let (x, y) = ((img.width() - side) / 2, (img.height() - side) / 2);
    square_jpeg(img.crop_imm(x, y, side, side))
}

fn square_jpeg(img: image::DynamicImage) -> Result<(Vec<u8>, (String, String)), CoverError> {
    let colors = colors_of(&img);
    let img = if img.width().max(img.height()) > 512 {
        img.resize_exact(512, 512, FilterType::CatmullRom)
    } else {
        img
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)
        .encode_image(&img.to_rgb8())
        .map_err(|_| CoverError::Decode)?;
    Ok((out, colors))
}

pub async fn fetch_cover(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, CoverError> {
    if !is_cover_url(url) {
        return Err(CoverError::InvalidUrl);
    }
    let mut res = http
        .get(url)
        .send()
        .await
        .map_err(|e| CoverError::Fetch(e.to_string()))?;
    if !res.status().is_success() {
        return Err(CoverError::Fetch(format!("Capa HTTP {}", res.status())));
    }
    if res.content_length().is_some_and(|l| l as usize > MAX_BYTES) {
        return Err(CoverError::TooLarge);
    }
    // CORE-06: só imagem. Página de erro/portal com 200 não vira "capa".
    let content_type = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !content_type.is_empty() && !content_type.starts_with("image/") {
        return Err(CoverError::Fetch(format!(
            "capa não é imagem ({content_type})"
        )));
    }
    let mut out = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| CoverError::Fetch(e.to_string()))?
    {
        if out.len() + chunk.len() > MAX_BYTES {
            return Err(CoverError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    if !looks_like_image(&out) {
        return Err(CoverError::Fetch(
            "capa com conteúdo que não é imagem".into(),
        ));
    }
    Ok(out)
}

/// CORE-06: assinatura de JPEG, PNG, WebP ou GIF (os formatos das capas).
pub fn looks_like_image(bytes: &[u8]) -> bool {
    const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(&PNG)
        || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
}

type CoverPair = (String, String);
type ColorCache = VecDeque<(String, CoverPair)>;
type ColorWaiters =
    HashMap<String, Vec<tokio::sync::oneshot::Sender<Result<CoverPair, CoverError>>>>;

#[derive(Clone)]
pub struct CoverColors {
    http: reqwest::Client,
    cache: Arc<Mutex<ColorCache>>,
    inflight: Arc<Mutex<ColorWaiters>>,
}

impl CoverColors {
    pub fn new() -> Result<Self, CoverError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| CoverError::Http(e.to_string()))?;
        Ok(Self {
            http,
            cache: Arc::new(Mutex::new(VecDeque::new())),
            inflight: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    fn cached(&self, url: &str) -> Option<(String, String)> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(u, _)| u == url)
            .map(|(_, colors)| colors.clone())
    }

    fn remember(&self, url: &str, colors: &(String, String)) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(u, _)| u != url);
        if cache.len() >= CACHE_MAX {
            cache.pop_front();
        }
        cache.push_back((url.to_owned(), colors.clone()));
    }

    /// Cores já conhecidas pelo `Track` (PFN-04): evita rede/decodificação
    /// quando a UI envia a cor da faixa.
    pub fn known(&self, url: &str, color: &str, secondary: &str) -> Option<(String, String)> {
        if !is_hex_color(color) || !is_hex_color(secondary) {
            return None;
        }
        let colors = (color.to_ascii_lowercase(), secondary.to_ascii_lowercase());
        if is_cover_url(url) {
            self.remember(url, &colors);
        }
        Some(colors)
    }

    pub async fn colors(&self, url: &str) -> Result<(String, String), CoverError> {
        if !is_cover_url(url) {
            return Err(CoverError::InvalidUrl);
        }
        if let Some(hit) = self.cached(url) {
            return Ok(hit);
        }
        let rx = {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if !inflight.contains_key(url) {
                inflight.insert(url.to_owned(), Vec::new());
                let this = self.clone();
                let key = url.to_owned();
                tokio::spawn(async move { this.load(key).await });
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            inflight
                .get_mut(url)
                .expect("single-flight registrado")
                .push(tx);
            rx
        };
        rx.await
            .unwrap_or_else(|_| Err(CoverError::Fetch("capa cancelada".into())))
    }

    async fn load(&self, url: String) {
        let result = async {
            let bytes = fetch_cover(&self.http, &url).await?;
            let decoded = tokio::task::spawn_blocking(move || colors_from_bytes(&bytes))
                .await
                .map_err(|_| CoverError::Decode)?;
            decoded
        }
        .await;
        if let Ok(colors) = &result {
            self.remember(&url, colors);
        }
        let waiters = self
            .inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&url)
            .unwrap_or_default();
        for waiter in waiters {
            let _ = waiter.send(result.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_signature_check() {
        assert!(looks_like_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(looks_like_image(&[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0
        ]));
        assert!(looks_like_image(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(looks_like_image(b"GIF89a..."));
        assert!(!looks_like_image(b"<html>portal</html>"));
        assert!(!looks_like_image(b""));
        assert!(!looks_like_image(b"RIFF\0\0\0\0WAVE"));
    }

    #[test]
    fn cover_hosts() {
        assert!(is_cover_url("https://lh3.googleusercontent.com/abc=w544"));
        assert!(is_cover_url("https://yt3.ggpht.com/x"));
        assert!(is_cover_url("https://i.ytimg.com/vi/x/hqdefault.jpg"));
        assert!(is_cover_url("https://i9.ytimg.com/vi/x/a.jpg"));
        assert!(!is_cover_url("http://lh3.googleusercontent.com/a"));
        assert!(!is_cover_url("https://evil.com/lh3.googleusercontent.com"));
        assert!(!is_cover_url(
            "https://lh3.googleusercontent.com.evil.com/a"
        ));
        assert!(!is_cover_url("https://user@lh3.googleusercontent.com/a"));
        assert!(!is_cover_url("https://lh3.googleusercontent.com:444/a"));
        assert!(!is_cover_url("https://lhx.googleusercontent.com/a"));
    }

    #[test]
    fn grey_cover_is_neutral_and_red_cover_is_red() {
        let grey: Vec<u8> = [128u8, 128, 128, 255].repeat(1024);
        assert_eq!(dominant_colors(&grey), (NEUTRAL.0.into(), NEUTRAL.1.into()));
        let red: Vec<u8> = [220u8, 20, 30, 255].repeat(1024);
        let (c1, c2) = dominant_colors(&red);
        assert!(c1.starts_with("#") && c1.len() == 7);
        let r = u8::from_str_radix(&c1[1..3], 16).unwrap();
        let g = u8::from_str_radix(&c1[3..5], 16).unwrap();
        assert!(r > 200 && g < 80, "{c1}");
        assert_ne!(c1, c2);
    }

    #[test]
    fn decodes_png_and_rejects_garbage() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 60, 220, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (c1, _) = colors_from_bytes(&png).unwrap();
        assert!(u8::from_str_radix(&c1[5..7], 16).unwrap() > 200, "{c1}");
        assert!(colors_from_bytes(b"not an image").is_err());
    }

    #[test]
    fn known_track_colors_skip_network_and_decode() {
        let covers = CoverColors::new().unwrap();
        assert_eq!(
            covers.known(
                "https://lh3.googleusercontent.com/abc=w544",
                "#AABBCC",
                "#112233"
            ),
            Some(("#aabbcc".into(), "#112233".into()))
        );
        assert!(covers
            .known("https://lh3.googleusercontent.com/a", "red", "")
            .is_none());
    }
}
