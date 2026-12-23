//! Downloads offline: mesma biblioteca, escolha de stream e download do desktop
//! (`yimusic_core::downloads`). A captura das URLs acontece no Kotlin, numa WebView.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use yimusic_core::cover::{fetch_cover, offline_cover_jpeg};
use yimusic_core::downloads::{
    candidate_from_url, choose_candidate, download_audio, sanitize_track, DlError, DownloadTrack,
    Entry, Library, StreamMeta, DEFAULT_QUOTA_GB, GB_BYTES,
};
use yimusic_core::util::write_atomic;
use yimusic_types::{AppError, LyricsData};

#[derive(uniffi::Record)]
pub struct StreamPick {
    pub url: String,
    pub clen: u64,
    pub mime: String,
    pub lkfs: Option<f64>,
    pub duration: f64,
}

#[derive(uniffi::Record)]
pub struct OfflineFile {
    pub path: String,
    /// Loudness da faixa, para a normalização.
    pub lkfs: Option<f64>,
}

#[uniffi::export(callback_interface)]
pub trait Progress: Send + Sync {
    fn update(&self, received: u64, total: u64);
}

/// Escolhe o stream de áudio entre as URLs vistas pela página.
#[uniffi::export]
pub fn pick_stream(urls: Vec<String>, meta_json: String) -> Option<StreamPick> {
    let meta: StreamMeta = serde_json::from_str(&meta_json).ok()?;
    let list: Vec<_> = urls.iter().filter_map(|u| candidate_from_url(u)).collect();
    let c = choose_candidate(&list, &meta)?;
    Some(StreamPick {
        url: c.url.clone(),
        clen: c.clen,
        mime: c.mime.clone(),
        lkfs: meta.lkfs.filter(|v| v.is_finite()),
        duration: if meta.precise_duration > 0.0 {
            meta.precise_duration
        } else if c.dur > 0.0 {
            c.dur
        } else {
            meta.length_seconds
        },
    })
}

pub struct Downloads {
    library: Mutex<Library>,
    cancel: AtomicBool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn failed(message: impl Into<String>) -> AppError {
    AppError::new("download", message.into())
}

impl Downloads {
    pub fn open(data_dir: &Path) -> Self {
        Self {
            library: Mutex::new(Library::open(&data_dir.join("downloads"))),
            cancel: AtomicBool::new(false),
        }
    }

    fn lib(&self) -> MutexGuard<'_, Library> {
        self.library.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn list(&self) -> Value {
        let lib = self.lib();
        let tracks: Vec<Value> = lib
            .public_tracks()
            .into_iter()
            .map(|t| {
                let cover = lib.cover_path(&t.id);
                let mut v = serde_json::to_value(&t).unwrap_or(Value::Null);
                if cover.is_file() {
                    v["cover"] = Value::String(format!("file://{}", cover.display()));
                }
                v
            })
            .collect();
        serde_json::json!({ "tracks": tracks, "totalBytes": lib.total_bytes() })
    }

    pub fn file(&self, id: &str) -> Option<OfflineFile> {
        let lib = self.lib();
        let (path, entry) = lib.audio_file(id)?;
        Some(OfflineFile {
            path: path.display().to_string(),
            lkfs: entry.lkfs,
        })
    }

    pub fn lyrics(&self, id: &str) -> Option<LyricsData> {
        self.lib().read_lyrics(id)
    }

    pub fn remove(&self, id: &str) {
        let mut lib = self.lib();
        lib.remove(id);
        let _ = lib.flush();
    }

    pub async fn download(
        &self,
        track_json: &str,
        pick: StreamPick,
        user_agent: &str,
        quota_gb: Option<u64>,
        lyrics: Option<LyricsData>,
        progress: Box<dyn Progress>,
    ) -> Result<(), AppError> {
        let raw: Value = serde_json::from_str(track_json).map_err(|_| AppError::invalid())?;
        let track: DownloadTrack = sanitize_track(&raw).ok_or_else(AppError::invalid)?;
        self.cancel.store(false, Ordering::Relaxed);
        let ext = if pick.mime.contains("mp4") {
            "m4a"
        } else {
            "webm"
        };
        let (part, dest) = {
            let lib = self.lib();
            std::fs::create_dir_all(lib.audio_dir()).map_err(|e| failed(e.to_string()))?;
            (lib.part_path(&track.id), lib.audio_path(&track.id, ext))
        };
        // Sem seguir redirecionamento: o host é validado antes (só googlevideo).
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| failed(e.to_string()))?;
        let total = pick.clen;
        let bytes = download_audio(&http, &pick.url, total, &part, &dest, &self.cancel, |got| {
            progress.update(got, total);
        })
        .await
        .map_err(|e| match e {
            DlError::Cancelled => AppError::new("cancelled", "Download cancelado."),
            DlError::Failed(m) => failed(m),
        })?;

        let mut color = track.color.clone();
        let mut secondary = track.secondary_color.clone();
        let mut has_cover = false;
        if let Ok(data) = fetch_cover(&http, &track.cover).await {
            if let Ok((jpeg, (c1, c2))) = offline_cover_jpeg(&data) {
                let path = self.lib().cover_path(&track.id);
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                has_cover = write_atomic(&path, &jpeg).is_ok();
                if color.is_empty() {
                    (color, secondary) = (c1, c2);
                }
            }
        }
        let mut lib = self.lib();
        let has_lyrics = lyrics
            .filter(|l| !l.lines.is_empty())
            .is_some_and(|l| lib.write_lyrics(&track.id, &l));
        lib.insert(Entry {
            id: track.id.clone(),
            title: track.title,
            artist: track.artist,
            artists: track.artists,
            album: track.album,
            duration: if track.duration > 0 {
                track.duration
            } else {
                pick.duration.round() as u64
            },
            precise_duration: pick.duration,
            lkfs: pick.lkfs,
            mime_type: pick.mime,
            ext: ext.into(),
            bytes,
            has_cover,
            has_lyrics,
            color,
            secondary_color: secondary,
            remote_cover: track.cover,
            downloaded_at: now_ms(),
        })
        .map_err(|_| failed("Não foi possível gravar a biblioteca de downloads."))?;
        let quota = quota_gb.unwrap_or(DEFAULT_QUOTA_GB) * GB_BYTES;
        lib.apply_quota(quota, &[&track.id]);
        lib.flush()
            .map_err(|_| failed("Não foi possível gravar a biblioteca de downloads."))
    }
}
