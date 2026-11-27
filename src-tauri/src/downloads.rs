use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue, Value};
use tauri::http::{Request, Response, StatusCode};
use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use yimusic_core::downloads::{
    candidate_from_url, choose_candidate, content_range_header, download_audio, migration_complete,
    offline_player_html, plan_media_slice, read_slice, safe_file_stem, sanitize_track,
    stage_library_copy, DlError, DownloadTrack, Entry, Library, StreamMeta, DEFAULT_QUOTA_GB,
    GB_BYTES, MAX_ENQUEUE,
};
use yimusic_core::innertube::parse::is_video_id;
use yimusic_core::lyrics::serialize_lrc;
use yimusic_core::paths;
use yimusic_core::util::write_atomic;
use yimusic_player::is_player_url;
use yimusic_types::{AppError, LyricsData};

use crate::player::{self, Player};
use crate::state::AppState;
use crate::MAIN_WINDOW;

type CmdResult<T> = Result<T, AppError>;

pub const STATE_EVENT: &str = "downloads:state";
/// PFN-02: evento leve de progresso consumido pela UI do Lote 3B.
/// Shape: `{ queue, totalBytes, downloadedCount }` — sem `tracks`.
pub const PROGRESS_EVENT: &str = "downloads:progress";
/// DAT-25-03: faixas apagadas pela cota (`{ ids, quotaGb }`), para a UI
/// avisar e não re-baixar automaticamente.
pub const EVICTED_EVENT: &str = "downloads:evicted";
/// DAT-25-09: quanto tempo um áudio servido ao player fica protegido da cota.
const SERVED_PROTECT: Duration = Duration::from_secs(600);

const QUEUE_FILE: &str = "queue.json";
/// Teto da fila restaurada (soma de vários `enqueue`, não um lote só).
const MAX_PERSISTED_QUEUE: usize = 2_000;

fn restorable_tracks(raw: &[Value], downloaded: impl Fn(&str) -> bool) -> Vec<DownloadTrack> {
    let mut seen = std::collections::HashSet::new();
    raw.iter()
        .take(MAX_PERSISTED_QUEUE)
        .filter_map(sanitize_track)
        .filter(|t| !downloaded(&t.id) && seen.insert(t.id.clone()))
        .collect()
}

fn recent_ids(
    served: &std::collections::HashMap<String, Instant>,
    now: Instant,
    window: Duration,
) -> Vec<String> {
    served
        .iter()
        .filter(|(_, at)| now.saturating_duration_since(**at) < window)
        .map(|(id, _)| id.clone())
        .collect()
}
const WORKER_LABEL: &str = "downloader";
const WATCH_URL: &str = "https://music.youtube.com/watch?v=";
const WORKER_IDLE: Duration = Duration::from_secs(15);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(120)];
const PROGRESS_EVERY: Duration = Duration::from_millis(500);
const MIGRATED_MARKER: &str = "downloads-migrated-v1";

#[derive(Clone)]
struct MigrationJob {
    legacy: PathBuf,
    target: PathBuf,
    marker: PathBuf,
}

struct LibraryPlan {
    dir: PathBuf,
    migration: Option<MigrationJob>,
    cleanup_legacy: Option<PathBuf>,
}

fn write_marker(marker: &std::path::Path) -> bool {
    if let Some(parent) = marker.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(marker, b"1").is_ok()
}

/// DAT-04: decide onde abrir a biblioteca sem copiar no startup.
///
/// O marcador só vale se o destino continuar válido; se o destino sumiu ou
/// ficou incompleto e o legado existe, o marcador é apagado e a migração é
/// retomada. A cópia em si roda depois, em background.
fn plan_library(local: &std::path::Path, data: &std::path::Path) -> LibraryPlan {
    let target = local.join("downloads");
    let legacy = data.join("downloads");
    let marker = local.join(MIGRATED_MARKER);
    if let Err(e) = std::fs::create_dir_all(local) {
        tracing::warn!("downloads: falha ao criar {}: {e}", local.display());
    }
    if marker.exists() {
        if !legacy.exists() {
            // Biblioteca local legitimamente vazia/apagada depois da migração.
            return LibraryPlan {
                dir: target,
                migration: None,
                cleanup_legacy: None,
            };
        }
        if target.exists() && migration_complete(&legacy, &target) {
            return LibraryPlan {
                dir: target,
                migration: None,
                // Crash após copiar/validar e antes de remover: limpa no boot.
                cleanup_legacy: Some(legacy),
            };
        }
        // Marcador mentiu: destino ausente/incompleto. Remover e remigrar.
        if let Err(e) = std::fs::remove_file(&marker) {
            tracing::warn!("downloads: falha ao invalidar marcador: {e}");
        }
    }
    if !legacy.exists() {
        write_marker(&marker);
        return LibraryPlan {
            dir: target,
            migration: None,
            cleanup_legacy: None,
        };
    }
    if target.exists() && migration_complete(&legacy, &target) {
        write_marker(&marker);
        return LibraryPlan {
            dir: target,
            migration: None,
            cleanup_legacy: Some(legacy),
        };
    }
    LibraryPlan {
        dir: legacy.clone(),
        migration: Some(MigrationJob {
            legacy,
            target,
            marker,
        }),
        cleanup_legacy: None,
    }
}

#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationProgress {
    running: bool,
    done: bool,
    borrowed: bool,
    copied: u64,
    error: String,
}

static MIGRATION_STATUS: OnceLock<Mutex<MigrationProgress>> = OnceLock::new();

fn migration_progress() -> MigrationProgress {
    MIGRATION_STATUS
        .get_or_init(|| Mutex::new(MigrationProgress::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn ensure_not_migrating(migrating: bool) -> CmdResult<()> {
    if migrating {
        Err(AppError::new(
            "migration",
            "A biblioteca de downloads está migrando. Aguarde a conclusão.",
        ))
    } else {
        Ok(())
    }
}

fn set_migration_status(f: impl FnOnce(&mut MigrationProgress)) {
    let mut st = MIGRATION_STATUS
        .get_or_init(|| Mutex::new(MigrationProgress::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    f(&mut st);
}

fn run_migration(app: &AppHandle, job: MigrationJob) {
    let d = app.state::<Downloads>();
    let staged = stage_library_copy(&job.legacy, &job.target);
    let valid = staged.is_ok() && migration_complete(&job.legacy, &job.target);
    if valid {
        // Ordem obrigatória: swap da Library para o destino ANTES de apagar o
        // legado. O gate de escrita impede comandos de gravar durante o swap.
        let mut error = String::new();
        {
            let _gate = d.library_gate.write().unwrap_or_else(|e| e.into_inner());
            *d.lib() = Library::open(&job.target);
            d.library_changed();
            if let Err(e) = std::fs::remove_dir_all(&job.legacy) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    error = format!("biblioteca migrada, mas o legado não foi removido: {e}");
                }
            }
            if !write_marker(&job.marker) {
                error = "biblioteca migrada, mas o marcador não foi gravado".into();
            }
            set_migration_status(|st| {
                st.running = false;
                st.done = true;
                st.borrowed = false;
                st.copied = 1;
                st.error = error;
            });
            d.migrating.store(false, Ordering::Release);
        }
    } else {
        let error = staged
            .err()
            .map(|e| e.to_string())
            .unwrap_or_else(|| "cópia incompleta".into());
        {
            let _gate = d.library_gate.write().unwrap_or_else(|e| e.into_inner());
            // Nada é removido: a Library continua apontando para o legado.
            set_migration_status(|st| {
                st.running = false;
                st.done = false;
                st.borrowed = true;
                st.error = error;
            });
            d.migrating.store(false, Ordering::Release);
        }
    }
    d.emit_state(app);
    d.wake.notify_waiters();
}

struct Job {
    track: DownloadTrack,
    status: &'static str,
    progress: f64,
    received: u64,
    expected: u64,
    error: String,
    attempts: usize,
    retry_at: Option<Instant>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct QueueItem {
    id: String,
    title: String,
    artist: String,
    cover: String,
    status: &'static str,
    progress: f64,
    received_bytes: u64,
    expected_bytes: u64,
    error: String,
    retrying: bool,
    retry_attempt: usize,
    retry_total: usize,
    retry_in_seconds: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DlState {
    /// PFN-02: array já serializado e versionado. O emit de progresso reusa os
    /// bytes em vez de clonar/ordenar/serializar a biblioteca a cada 120 ms.
    tracks: Arc<Box<RawValue>>,
    queue: Vec<QueueItem>,
    total_bytes: u64,
    migration: MigrationProgress,
}

struct TrackSnapshot {
    version: u64,
    tracks: Arc<Box<RawValue>>,
    total_bytes: u64,
    downloaded_count: usize,
}

/// PFN-02: payload leve emitido a cada ~500 ms durante o progresso.
/// Não contém a biblioteca (`Vec<Track>`); a UI completa vem de `STATE_EVENT`.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DownloadsProgress {
    queue: Vec<QueueItem>,
    total_bytes: u64,
    downloaded_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    added: usize,
    skipped: usize,
    state: DlState,
}

struct StreamInfo {
    url: String,
    clen: u64,
    mime: String,
    lkfs: Option<f64>,
    precise_duration: f64,
}

pub struct Downloads {
    lib: Mutex<Library>,
    /// Fecha a janela entre "checou migrating" e "escreveu na biblioteca".
    library_gate: std::sync::RwLock<()>,
    migrating: AtomicBool,
    pending_migration: Mutex<Option<MigrationJob>>,
    pending_cleanup: Mutex<Option<PathBuf>>,
    queue: Mutex<Vec<Job>>,
    active: Mutex<Option<(String, Arc<AtomicBool>)>>,
    quota_gb: AtomicU64,
    /// DAT-25-09: ids servidos pelo protocolo de mídia (instante do último
    /// pedido). Áudio aberto há pouco não sai pela cota.
    served: Mutex<std::collections::HashMap<String, Instant>>,
    /// Serializa "foto da fila + gravação do queue.json": uma foto antiga não
    /// sobrescreve uma mais nova.
    queue_io: Mutex<()>,
    /// No fechamento do app a fila já foi gravada; o worker cancelado não pode
    /// apagar o arquivo depois.
    queue_frozen: AtomicBool,
    wake: tokio::sync::Notify,
    http: reqwest::Client,
    cover_http: reqwest::Client,
    cookie_sig: Mutex<Option<u64>>,
    epoch: AtomicU64,
    token: String,
    last_progress: Mutex<Option<Instant>>,
    progress_pending: AtomicBool,
    library_version: AtomicU64,
    library_snapshot: Mutex<TrackSnapshot>,
    last_index_flush: Mutex<Instant>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn failed(msg: impl Into<String>) -> DlError {
    DlError::Failed(msg.into())
}

fn observer_script(token: &str) -> String {
    format!(
        r#"(() => {{
  if (window.top !== window || location.hostname !== "music.youtube.com") return;
  // Depois de tocar a página registra beforeunload: na janela oculta o diálogo invisível travava a próxima faixa
  const origAdd = EventTarget.prototype.addEventListener;
  EventTarget.prototype.addEventListener = function (type, ...rest) {{
    if (type === "beforeunload" && this === window) return;
    return origAdd.call(this, type, ...rest);
  }};
  Object.defineProperty(window, "onbeforeunload", {{ get: () => null, set: () => {{}}, configurable: false }});
  const urls = [];
  Object.defineProperty(window, "__ymdl_{token}", {{ value: urls }});
  try {{
    new PerformanceObserver((list) => {{
      for (const e of list.getEntries()) {{
        if (urls.length < 300 && String(e.name).includes("googlevideo.com/videoplayback")) urls.push(e.name);
      }}
    }}).observe({{ type: "resource", buffered: true }});
  }} catch {{}}
}})();"#
    )
}

fn poll_script(token: &str, id: &str) -> String {
    format!(
        r##"(() => {{
  try {{
    const urls = (window.__ymdl_{token} || []).slice();
    const skip = document.querySelector(".ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button");
    if (skip) skip.click();
    const mp = document.querySelector("#movie_player");
    if (!mp || typeof mp.getPlayerResponse !== "function") return {{ urls }};
    const pr = mp.getPlayerResponse();
    const vid = pr?.videoDetails?.videoId || mp.getVideoData?.()?.video_id || "";
    if (vid !== "{id}") return {{ urls }};
    const st = pr?.playabilityStatus?.status || "";
    if (st === "ERROR" || st === "UNPLAYABLE" || st === "LOGIN_REQUIRED")
      return {{ unplayable: String(pr?.playabilityStatus?.reason || "Faixa indisponível para download.") }};
    const ad = document.querySelector("#movie_player.ad-showing") !== null;
    const v = document.querySelector("video");
    if (v && v.paused && !ad) v.play().catch(() => {{}});
    const fmts = (pr?.streamingData?.adaptiveFormats || []).filter((f) => String(f.mimeType).startsWith("audio/"));
    const clens = fmts.map((f) => Number(f.contentLength || 0)).filter((n) => n > 0);
    const ms = fmts.map((f) => Number(f.approxDurationMs || 0)).filter((n) => n > 0);
    const a = pr?.playerConfig?.audioConfig || {{}};
    const lkfs = [a.trackAbsoluteLoudnessLkfs, a.perceptualLoudnessDb, Number.isFinite(a.loudnessDb) ? a.loudnessDb - 7 : NaN]
      .map(Number).find((n) => Number.isFinite(n));
    return {{ urls, meta: {{ clens, lengthSeconds: Number(pr?.videoDetails?.lengthSeconds || 0),
      preciseDuration: ms.length ? Math.min(...ms) / 1000 : 0, lkfs: Number.isFinite(lkfs) ? lkfs : null }} }};
  }} catch {{ return null; }}
}})()"##
    )
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Poll {
    urls: Vec<String>,
    meta: Option<StreamMeta>,
    unplayable: Option<String>,
}

impl Downloads {
    pub fn new() -> Result<Self, AppError> {
        let ua = player::chrome_user_agent();
        let build = |timeout: u64| -> CmdResult<reqwest::Client> {
            reqwest::Client::builder()
                .user_agent(ua.clone())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(timeout))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| AppError::new("network", format!("cliente HTTP: {e}")))
        };
        let plan = plan_library(&paths::local_dir(), &paths::data_dir());
        if plan.migration.is_some() {
            let mut st = MIGRATION_STATUS
                .get_or_init(|| Mutex::new(MigrationProgress::default()))
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            st.running = true;
            st.borrowed = true;
        }
        Ok(Self {
            lib: Mutex::new(Library::open(&plan.dir)),
            library_gate: std::sync::RwLock::new(()),
            migrating: AtomicBool::new(plan.migration.is_some()),
            pending_migration: Mutex::new(plan.migration),
            pending_cleanup: Mutex::new(plan.cleanup_legacy),
            queue: Mutex::new(Vec::new()),
            active: Mutex::new(None),
            quota_gb: AtomicU64::new(DEFAULT_QUOTA_GB),
            served: Mutex::new(std::collections::HashMap::new()),
            queue_io: Mutex::new(()),
            queue_frozen: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            http: build(60)?,
            cover_http: build(8)?,
            cookie_sig: Mutex::new(None),
            epoch: AtomicU64::new(0),
            token: player::random_token(),
            last_progress: Mutex::new(None),
            progress_pending: AtomicBool::new(false),
            library_version: AtomicU64::new(0),
            library_snapshot: Mutex::new(TrackSnapshot {
                version: u64::MAX,
                tracks: Arc::new(RawValue::from_string("[]".into()).expect("array vazio")),
                total_bytes: 0,
                downloaded_count: 0,
            }),
            last_index_flush: Mutex::new(Instant::now()),
        })
    }

    fn lib(&self) -> std::sync::MutexGuard<'_, Library> {
        self.lib.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// PFN-01: índice em lote; chamado no fim do job/comando.
    fn flush_library(&self) -> std::io::Result<()> {
        let result = self.lib().flush();
        if result.is_ok() {
            *self
                .last_index_flush
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Instant::now();
        }
        result
    }

    /// PFN-01: no máximo uma gravação por segundo durante a fila; `force`
    /// fecha o lote quando o worker fica ocioso ou no fechamento.
    fn flush_library_debounced(&self, force: bool) -> std::io::Result<()> {
        if !self.lib().is_dirty() {
            return Ok(());
        }
        let due = force
            || self
                .last_index_flush
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed()
                >= Duration::from_secs(1);
        if !due {
            return Ok(());
        }
        self.flush_library()
    }

    /// Escritas na biblioteca só começam se a migração não estiver ativa. O
    /// guard mantém a janela fechada durante o swap de `lib`.
    fn begin_write(&self) -> CmdResult<std::sync::RwLockReadGuard<'_, ()>> {
        let guard = self.library_gate.read().unwrap_or_else(|e| e.into_inner());
        ensure_not_migrating(self.migrating.load(Ordering::Acquire))?;
        Ok(guard)
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn active_id(&self) -> Option<String> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|(id, _)| id.clone())
    }

    pub fn is_offline(&self, id: &str) -> bool {
        self.lib().audio_file(id).is_some()
    }

    fn library_changed(&self) {
        self.library_version.fetch_add(1, Ordering::AcqRel);
    }

    fn snapshot(&self) -> (Arc<Box<RawValue>>, u64, usize) {
        let version = self.library_version.load(Ordering::Acquire);
        let mut cached = self
            .library_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cached.version == version {
            return (
                Arc::clone(&cached.tracks),
                cached.total_bytes,
                cached.downloaded_count,
            );
        }
        let (tracks, total_bytes) = {
            let lib = self.lib();
            (lib.public_tracks(), lib.total_bytes())
        };
        let downloaded_count = tracks.len();
        let tracks = Arc::new(
            serde_json::value::to_raw_value(&tracks)
                .unwrap_or_else(|_| RawValue::from_string("[]".into()).expect("array JSON vazio")),
        );
        *cached = TrackSnapshot {
            version,
            tracks: Arc::clone(&tracks),
            total_bytes,
            downloaded_count,
        };
        (tracks, total_bytes, downloaded_count)
    }

    fn queue_items(&self) -> Vec<QueueItem> {
        let now = Instant::now();
        self.jobs()
            .iter()
            .map(|j| {
                let retrying = j.retry_at.is_some();
                QueueItem {
                    id: j.track.id.clone(),
                    title: j.track.title.clone(),
                    artist: j.track.artist.clone(),
                    cover: j.track.cover.clone(),
                    status: j.status,
                    progress: j.progress,
                    received_bytes: j.received,
                    expected_bytes: j.expected,
                    error: j.error.clone(),
                    retrying,
                    retry_attempt: if retrying { j.attempts } else { 0 },
                    retry_total: RETRY_DELAYS.len(),
                    retry_in_seconds: j.retry_at.map_or(0, |t| {
                        t.saturating_duration_since(now).as_secs_f64().ceil() as u64
                    }),
                }
            })
            .collect()
    }

    pub fn state(&self) -> DlState {
        let (tracks, total_bytes, _) = self.snapshot();
        DlState {
            tracks,
            queue: self.queue_items(),
            total_bytes,
            migration: migration_progress(),
        }
    }

    /// PFN-02: `downloads:state` só em mudança estrutural (add/remove/fim de
    /// job/migração/cota). O progresso usa `emit_progress`.
    fn emit_state(&self, app: &AppHandle) {
        if app.state::<AppState>().lock().is_locked() {
            return;
        }
        *self.last_progress.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.progress_pending.store(false, Ordering::Relaxed);
        let _ = app.emit_to(MAIN_WINDOW, STATE_EVENT, self.state());
    }

    /// PFN-02: payload leve a cada ~500 ms; sem clonar/serializar a biblioteca.
    fn emit_progress(&self, app: &AppHandle) {
        if app.state::<AppState>().lock().is_locked() {
            return;
        }
        let mut last = self.last_progress.lock().unwrap_or_else(|e| e.into_inner());
        let due = last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
        if due {
            *last = Some(Instant::now());
            drop(last);
            self.progress_pending.store(false, Ordering::Relaxed);
            let (_, total_bytes, downloaded_count) = self.snapshot();
            let payload = DownloadsProgress {
                queue: self.queue_items(),
                total_bytes,
                downloaded_count,
            };
            let _ = app.emit_to(MAIN_WINDOW, PROGRESS_EVENT, payload);
        } else if !self.progress_pending.swap(true, Ordering::Relaxed) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(PROGRESS_EVERY).await;
                let d = app.state::<Downloads>();
                if d.progress_pending.load(Ordering::Relaxed) {
                    d.emit_progress(&app);
                }
            });
        }
    }

    /// DAT-25-11: a fila (o que ainda não terminou) vai para `queue.json`, para
    /// sobreviver ao fechamento do app. Fila vazia apaga o arquivo.
    fn persist_queue(&self) {
        let _io = self.queue_io.lock().unwrap_or_else(|e| e.into_inner());
        if self.queue_frozen.load(Ordering::Acquire) {
            return;
        }
        self.write_queue_file();
    }

    /// Só com `queue_io` travado.
    fn write_queue_file(&self) {
        // O job ativo com cancelamento pedido não volta no próximo boot.
        let cancelled = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(_, flag)| flag.load(Ordering::Relaxed))
            .map(|(id, _)| id.clone());
        let tracks: Vec<DownloadTrack> = self
            .jobs()
            .iter()
            .filter(|j| cancelled.as_deref() != Some(j.track.id.as_str()))
            .map(|j| j.track.clone())
            .collect();
        let path = self.lib().dir().join(QUEUE_FILE);
        if tracks.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        match serde_json::to_vec(&tracks) {
            Ok(body) => {
                if let Err(e) = write_atomic(&path, &body) {
                    tracing::warn!("downloads: fila não foi gravada: {e}");
                }
            }
            Err(e) => tracing::warn!("downloads: fila não serializou: {e}"),
        }
    }

    /// Recoloca na fila o que estava pendente no fechamento anterior. Faixa já
    /// baixada ou repetida é ignorada; o arquivo passa pela mesma validação
    /// do `enqueue`.
    fn restore_queue(&self) -> usize {
        let path = self.lib().dir().join(QUEUE_FILE);
        let Ok(bytes) = std::fs::read(&path) else {
            return 0;
        };
        let raw: Vec<Value> = serde_json::from_slice(&bytes).unwrap_or_default();
        let tracks = restorable_tracks(&raw, |id| self.lib().audio_file(id).is_some());
        let mut jobs = self.jobs();
        let mut restored = 0;
        for track in tracks {
            if jobs.iter().any(|j| j.track.id == track.id) {
                continue;
            }
            jobs.push(Job {
                track,
                status: "queued",
                progress: 0.0,
                received: 0,
                expected: 0,
                error: String::new(),
                attempts: 0,
                retry_at: None,
            });
            restored += 1;
        }
        restored
    }

    fn note_served(&self, id: &str) {
        let mut served = self.served.lock().unwrap_or_else(|e| e.into_inner());
        served.retain(|_, at| at.elapsed() < SERVED_PROTECT);
        served.insert(id.to_owned(), Instant::now());
    }

    fn recently_served(&self) -> Vec<String> {
        recent_ids(
            &self.served.lock().unwrap_or_else(|e| e.into_inner()),
            Instant::now(),
            SERVED_PROTECT,
        )
    }

    fn quota_bytes(&self) -> u64 {
        self.quota_gb.load(Ordering::Relaxed) * GB_BYTES
    }

    fn apply_quota(&self, app: &AppHandle) {
        let playing = app.state::<Player>().now_playing();
        let active = self.active_id().unwrap_or_default();
        let quota = self.quota_bytes();
        let removed = {
            let mut lib = self.lib();
            // Foto dos servidos sob a trava da biblioteca: o `handle_media`
            // registra o servido na mesma seção crítica do lookup.
            let recent = self.recently_served();
            let mut protected: Vec<&str> = vec![playing.as_str(), active.as_str()];
            protected.extend(recent.iter().map(String::as_str));
            protected.retain(|s| !s.is_empty());
            let removed = lib.apply_quota(quota, &protected);
            // PFN-01: cota sem remoção não pode gerar escrita/fsync; o lote do
            // worker grava o insert pendente no momento certo.
            if !removed.is_empty() {
                if let Err(e) = lib.flush() {
                    tracing::warn!("downloads: falha ao gravar índice após cota: {e}");
                } else {
                    *self
                        .last_index_flush
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Instant::now();
                }
            }
            removed
        };
        if !removed.is_empty() {
            self.library_changed();
            tracing::info!("downloads: cota removeu {} faixa(s)", removed.len());
            let _ = app.emit_to(
                MAIN_WINDOW,
                EVICTED_EVENT,
                json!({ "ids": removed, "quotaGb": self.quota_gb.load(Ordering::Relaxed) }),
            );
        }
    }

    pub fn enqueue(&self, app: &AppHandle, raw: &[Value]) -> AddResult {
        self.apply_quota(app);
        let (mut added, mut skipped) = (0, 0);
        for track in raw.iter().take(MAX_ENQUEUE).filter_map(sanitize_track) {
            if self.lib().audio_file(&track.id).is_some() {
                skipped += 1;
                continue;
            }
            let mut jobs = self.jobs();
            // Teto da fila inteira = o que o boot restaura.
            let full = jobs.len() >= MAX_PERSISTED_QUEUE;
            match jobs.iter_mut().find(|j| j.track.id == track.id) {
                Some(j) if j.status == "error" => {
                    j.status = "queued";
                    j.error.clear();
                    j.progress = 0.0;
                    j.received = 0;
                    j.attempts = 0;
                    j.retry_at = None;
                    added += 1;
                }
                Some(_) => skipped += 1,
                None if full => skipped += 1,
                None => {
                    jobs.push(Job {
                        track,
                        status: "queued",
                        progress: 0.0,
                        received: 0,
                        expected: 0,
                        error: String::new(),
                        attempts: 0,
                        retry_at: None,
                    });
                    added += 1;
                }
            }
        }
        if added > 0 {
            self.persist_queue();
            self.emit_state(app);
            self.wake.notify_one();
        }
        AddResult {
            added,
            skipped,
            state: self.state(),
        }
    }

    pub fn cancel(&self, app: &AppHandle, id: &str) {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if id == "all" {
            self.jobs()
                .retain(|j| active.as_ref().is_some_and(|(a, _)| *a == j.track.id));
            if let Some((_, flag)) = active {
                flag.store(true, Ordering::Relaxed);
            }
        } else if let Some((_, flag)) = active.filter(|(a, _)| a == id) {
            flag.store(true, Ordering::Relaxed);
        } else {
            self.jobs().retain(|j| j.track.id != id);
        }
        self.persist_queue();
        self.emit_state(app);
    }

    pub fn remove(&self, app: &AppHandle, id: &str) {
        self.cancel_active_if(id);
        self.jobs().retain(|j| j.track.id != id);
        self.persist_queue();
        {
            let mut lib = self.lib();
            lib.remove(id);
            if let Err(e) = lib.flush() {
                tracing::warn!("downloads: falha ao gravar índice ao remover: {e}");
            }
        }
        self.library_changed();
        self.emit_state(app);
    }

    pub fn clear(&self, app: &AppHandle) {
        self.jobs().clear();
        self.persist_queue();
        if let Some((_, flag)) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            flag.store(true, Ordering::Relaxed);
        }
        {
            let mut lib = self.lib();
            lib.clear();
            if let Err(e) = lib.flush() {
                tracing::warn!("downloads: falha ao gravar índice ao limpar: {e}");
            }
        }
        self.library_changed();
        self.emit_state(app);
    }

    fn cancel_active_if(&self, id: &str) {
        if let Some((a, flag)) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if a == id {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Fechamento do app: grava a fila como está e impede que o worker
    /// cancelado a apague depois (`stop_worker` esvazia os jobs).
    pub fn freeze_queue(&self) {
        // Gravar e congelar sob a mesma trava: um `persist_queue` do worker que
        // chegue depois vê o congelamento e não apaga o arquivo.
        let _io = self.queue_io.lock().unwrap_or_else(|e| e.into_inner());
        if !self.queue_frozen.load(Ordering::Acquire) {
            self.write_queue_file();
        }
        self.queue_frozen.store(true, Ordering::Release);
    }

    pub fn stop_worker(&self, app: &AppHandle) {
        self.epoch.fetch_add(1, Ordering::Relaxed);
        self.jobs().clear();
        // Logout: a fila da conta sai do disco já (no fechamento do app ela
        // está congelada e este persist não faz nada).
        self.persist_queue();
        if let Some((_, flag)) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            flag.store(true, Ordering::Relaxed);
        }
        // PFN-01: fecha o lote mesmo se o worker for interrompido no meio.
        let _ = self.flush_library_debounced(true);
        if let Some(w) = app.get_webview_window(WORKER_LABEL) {
            let _ = w.destroy();
        }
        *self.cookie_sig.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn wipe_all(&self, app: &AppHandle) -> bool {
        if self.migrating.load(Ordering::Acquire) {
            tracing::warn!("downloads: purga recusada durante a migração da biblioteca");
            return false;
        }
        self.stop_worker(app);
        remove_dir_soon(paths::local_dir().join("webview-downloader"));
        let wiped = self.lib().wipe();
        self.library_changed();
        wiped
    }

    pub fn lyrics(&self, id: &str) -> Option<LyricsData> {
        self.lib().read_lyrics(id)
    }

    pub fn start(app: AppHandle) {
        {
            let d = app.state::<Downloads>();
            let pending = d
                .pending_migration
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(job) = pending {
                let app = app.clone();
                std::thread::spawn(move || run_migration(&app, job));
            }
            let cleanup = d
                .pending_cleanup
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(legacy) = cleanup {
                let app = app.clone();
                std::thread::spawn(move || {
                    let d = app.state::<Downloads>();
                    let _gate = d.library_gate.write().unwrap_or_else(|e| e.into_inner());
                    if let Err(e) = std::fs::remove_dir_all(&legacy) {
                        if e.kind() != std::io::ErrorKind::NotFound {
                            tracing::warn!(
                                "downloads: legado {} já migrado, mas não removido: {e}",
                                legacy.display()
                            );
                        }
                    }
                });
            }
        }
        {
            let d = app.state::<Downloads>();
            let restored = d.restore_queue();
            if restored > 0 {
                tracing::info!("downloads: {restored} item(ns) da fila anterior retomado(s)");
                d.wake.notify_one();
            }
        }
        tauri::async_runtime::spawn(async move {
            let d = app.state::<Downloads>();
            let mut idle_since = Instant::now();
            loop {
                if d.migrating.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
                let next = {
                    let now = Instant::now();
                    let mut jobs = d.jobs();
                    let pick = jobs
                        .iter_mut()
                        .find(|j| j.status == "queued" && j.retry_at.is_none_or(|t| t <= now));
                    pick.map(|j| {
                        j.status = "preparing";
                        j.progress = 0.0;
                        j.error.clear();
                        j.retry_at = None;
                        j.track.clone()
                    })
                };
                if let Some(track) = next {
                    d.run_job(&app, track).await;
                    d.persist_queue();
                    idle_since = Instant::now();
                    continue;
                }
                // PFN-01: fila esvaziou (ou só restam retries); fecha o lote
                // agora, sem esperar os 15 s de WORKER_IDLE.
                let _ = d.flush_library_debounced(true);
                let retry_wait = d
                    .jobs()
                    .iter()
                    .filter_map(|j| j.retry_at)
                    .min()
                    .map(|t| t.saturating_duration_since(Instant::now()));
                let worker = app.get_webview_window(WORKER_LABEL);
                if worker.is_some() && idle_since.elapsed() >= WORKER_IDLE {
                    if let Some(w) = worker {
                        let _ = w.destroy();
                    }
                    continue;
                }
                let idle_wait = app
                    .get_webview_window(WORKER_LABEL)
                    .map(|_| WORKER_IDLE.saturating_sub(idle_since.elapsed()));
                let wait = [retry_wait, idle_wait].into_iter().flatten().min();
                match wait {
                    Some(w) => {
                        let _ =
                            tokio::time::timeout(w + Duration::from_millis(20), d.wake.notified())
                                .await;
                    }
                    None => d.wake.notified().await,
                }
                d.emit_progress(&app);
            }
        });
    }

    async fn run_job(&self, app: &AppHandle, track: DownloadTrack) {
        let cancel = Arc::new(AtomicBool::new(false));
        *self.active.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((track.id.clone(), cancel.clone()));
        let epoch = self.epoch.load(Ordering::Relaxed);
        self.emit_state(app);

        let main = async {
            let info = self.capture(app, &track.id, &cancel).await?;
            let bytes = self.download(app, &track, &info, &cancel).await?;
            Ok::<_, DlError>((info, bytes))
        };
        let (res, (cover, has_lyrics)) = tokio::join!(main, async {
            tokio::join!(self.cache_cover(&track), self.cache_lyrics(app, &track))
        });

        if self.epoch.load(Ordering::Relaxed) != epoch {
            let mut lib = self.lib();
            lib.remove(&track.id);
            let _ = lib.flush();
            self.library_changed();
        } else {
            match res {
                Ok((info, bytes)) => {
                    let (has_cover, color, secondary_color) = cover;
                    let ext = if info.mime.contains("mp4") {
                        "m4a"
                    } else {
                        "webm"
                    };
                    let inserted = self.lib().insert(Entry {
                        id: track.id.clone(),
                        title: track.title.clone(),
                        artist: track.artist.clone(),
                        artists: track.artists.clone(),
                        album: track.album.clone(),
                        duration: if track.duration > 0 {
                            track.duration
                        } else {
                            info.precise_duration.round() as u64
                        },
                        precise_duration: if info.precise_duration > 0.0 {
                            info.precise_duration
                        } else {
                            track.duration as f64
                        },
                        lkfs: info.lkfs,
                        mime_type: info.mime.clone(),
                        ext: ext.into(),
                        bytes,
                        has_cover,
                        has_lyrics,
                        color,
                        secondary_color,
                        remote_cover: track.cover.clone(),
                        downloaded_at: now_ms(),
                    });
                    if let Err(e) = inserted {
                        tracing::warn!("downloads: falha ao gravar index.json: {e}");
                        self.lib().remove(&track.id);
                        self.mark_error(
                            &track.id,
                            "Não foi possível gravar a biblioteca de downloads.",
                        );
                    } else {
                        self.apply_quota(app);
                        // DAT-25-02: o job só sai da fila com o índice gravado.
                        // O debounce devolvia Ok sem gravar e o sweep do boot
                        // seguinte apagava o áudio se o Drop falhasse.
                        let flushed = self.flush_library_debounced(true);
                        self.library_changed();
                        if let Err(e) = flushed {
                            tracing::warn!("downloads: falha ao gravar index.json: {e}");
                            let mut lib = self.lib();
                            lib.remove(&track.id);
                            let _ = lib.flush();
                            drop(lib);
                            self.mark_error(
                                &track.id,
                                "Não foi possível gravar a biblioteca de downloads.",
                            );
                        } else {
                            self.jobs().retain(|j| j.track.id != track.id);
                        }
                    }
                }
                Err(DlError::Cancelled) => {
                    self.jobs().retain(|j| j.track.id != track.id);
                    self.discard_extras(&track.id);
                }
                Err(DlError::Failed(msg)) => {
                    self.mark_error(&track.id, &msg);
                    self.discard_extras(&track.id);
                }
            }
        }
        *self.active.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.emit_state(app);
    }

    fn discard_extras(&self, id: &str) {
        let lib = self.lib();
        if lib.get(id).is_none() {
            let _ = std::fs::remove_file(lib.cover_path(id));
            let _ = std::fs::remove_file(lib.lyrics_path(id));
        }
    }

    fn mark_error(&self, id: &str, msg: &str) {
        let msg: String = msg.chars().take(160).collect();
        let mut jobs = self.jobs();
        let Some(j) = jobs.iter_mut().find(|j| j.track.id == id) else {
            return;
        };
        j.attempts += 1;
        j.error = msg.clone();
        j.progress = 0.0;
        match RETRY_DELAYS.get(j.attempts - 1) {
            Some(delay) => {
                j.status = "queued";
                j.retry_at = Some(Instant::now() + *delay);
            }
            None => {
                j.status = "error";
                j.retry_at = None;
                yimusic_core::logging::write(
                    &paths::data_dir(),
                    "backend",
                    "Download",
                    &format!("Download falhou ({id}): {msg}"),
                    "",
                );
            }
        }
    }

    async fn ensure_worker(&self, app: &AppHandle) -> Result<WebviewWindow, DlError> {
        let w = match app.get_webview_window(WORKER_LABEL) {
            Some(w) => w,
            None => {
                let show =
                    cfg!(debug_assertions) && std::env::var_os("YIMUSIC_SHOW_PLAYER").is_some();
                let blank = Url::parse("about:blank").map_err(|e| failed(e.to_string()))?;
                let w = WebviewWindowBuilder::new(app, WORKER_LABEL, WebviewUrl::External(blank))
                    .title("YiMusic — Downloader")
                    .inner_size(900.0, 600.0)
                    .visible(show)
                    .skip_taskbar(!show)
                    .focused(false)
                    .data_directory(paths::local_dir().join("webview-downloader"))
                    .incognito(true)
                    .additional_browser_args(player::BROWSER_ARGS)
                    .user_agent(&player::chrome_user_agent())
                    .initialization_script(observer_script(&self.token))
                    .on_navigation(|url| {
                        url.as_str() == "about:blank"
                            || is_player_url(url.scheme(), url.host_str().unwrap_or(""))
                    })
                    .on_new_window(|_, _| NewWindowResponse::Deny)
                    .on_download(|_, _| false)
                    .build()
                    .map_err(|e| failed(e.to_string()))?;
                *self.cookie_sig.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let w2 = w.clone();
                tauri::async_runtime::spawn_blocking(move || player::native::set_muted(&w2, true))
                    .await
                    .map_err(|e| failed(e.to_string()))?
                    .map_err(failed)?;
                w
            }
        };
        let cookie = app
            .state::<AppState>()
            .ytm
            .session_cookie()
            .unwrap_or_default();
        let want = player::sig(&cookie);
        if *self.cookie_sig.lock().unwrap_or_else(|e| e.into_inner()) != Some(want) {
            let w2 = w.clone();
            let pairs = yimusic_player::parse_cookie_string(&cookie);
            tauri::async_runtime::spawn_blocking(move || {
                player::native::replace_cookies(&w2, &pairs)
            })
            .await
            .map_err(|e| failed(e.to_string()))?
            .map_err(failed)?;
            *self.cookie_sig.lock().unwrap_or_else(|e| e.into_inner()) = Some(want);
        }
        Ok(w)
    }

    async fn capture(
        &self,
        app: &AppHandle,
        id: &str,
        cancel: &AtomicBool,
    ) -> Result<StreamInfo, DlError> {
        let w = self.ensure_worker(app).await?;
        let url = Url::parse(&format!("{WATCH_URL}{id}")).map_err(|e| failed(e.to_string()))?;
        w.navigate(url)
            .map_err(|_| failed("Falha de rede ao abrir a faixa para download."))?;
        let result = self.poll_capture(&w, id, cancel).await;
        if let Ok(blank) = Url::parse("about:blank") {
            let _ = w.navigate(blank);
        }
        result
    }

    async fn poll_capture(
        &self,
        w: &WebviewWindow,
        id: &str,
        cancel: &AtomicBool,
    ) -> Result<StreamInfo, DlError> {
        let started = Instant::now();
        let js = poll_script(&self.token, id);
        let mut last = String::from("sem resposta da página");
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if cancel.load(Ordering::Relaxed) {
                return Err(DlError::Cancelled);
            }
            if started.elapsed() > CAPTURE_TIMEOUT {
                let msg = "Tempo esgotado ao obter o stream de áudio no YouTube Music.";
                return Err(failed(if cfg!(debug_assertions) {
                    format!("{msg} [{last}]")
                } else {
                    msg.to_owned()
                }));
            }
            let (w2, js2) = (w.clone(), js.clone());
            let Ok(Ok(raw)) = tauri::async_runtime::spawn_blocking(move || {
                player::native::execute_script(&w2, &js2)
            })
            .await
            else {
                continue;
            };
            let Ok(Some(poll)) = serde_json::from_str::<Option<Poll>>(&raw) else {
                continue;
            };
            if let Some(reason) = poll.unplayable {
                return Err(failed(reason.chars().take(160).collect::<String>()));
            }
            let candidates: Vec<_> = poll
                .urls
                .iter()
                .filter_map(|u| candidate_from_url(u))
                .collect();
            if cfg!(debug_assertions) {
                let seen: Vec<String> = poll
                    .urls
                    .iter()
                    .filter_map(|u| reqwest::Url::parse(u).ok())
                    .map(|u| {
                        let q: std::collections::HashMap<_, _> = u.query_pairs().collect();
                        let g = |k: &str| q.get(k).map(|v| v.to_string()).unwrap_or_default();
                        format!("{}/{}/{}/{}", g("itag"), g("clen"), g("mime"), g("sabr"))
                    })
                    .collect();
                last = format!(
                    "urls {}: {} | candidatos {} | meta {:?}",
                    poll.urls.len(),
                    seen.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
                    candidates.len(),
                    poll.meta.as_ref().map(|m| (&m.clens, m.length_seconds))
                );
            }
            let Some(meta) = poll.meta else {
                continue;
            };
            if let Some(c) = choose_candidate(&candidates, &meta) {
                return Ok(StreamInfo {
                    url: c.url.clone(),
                    clen: c.clen,
                    mime: c.mime.clone(),
                    lkfs: meta.lkfs.filter(|v| v.is_finite()),
                    precise_duration: if meta.precise_duration > 0.0 {
                        meta.precise_duration
                    } else if c.dur > 0.0 {
                        c.dur
                    } else {
                        meta.length_seconds
                    },
                });
            }
        }
    }

    async fn download(
        &self,
        app: &AppHandle,
        track: &DownloadTrack,
        info: &StreamInfo,
        cancel: &AtomicBool,
    ) -> Result<u64, DlError> {
        let ext = if info.mime.contains("mp4") {
            "m4a"
        } else {
            "webm"
        };
        let (part, dest) = {
            let lib = self.lib();
            (lib.part_path(&track.id), lib.audio_path(&track.id, ext))
        };
        self.update_job(&track.id, |j| {
            j.status = "downloading";
            j.expected = info.clen;
            j.received = 0;
            j.progress = 0.0;
        });
        self.emit_progress(app);
        let clen = info.clen;
        download_audio(&self.http, &info.url, clen, &part, &dest, cancel, |got| {
            self.update_job(&track.id, |j| {
                j.received = got;
                if clen > 0 {
                    j.progress = (got as f64 / clen as f64).min(0.99);
                }
            });
            self.emit_progress(app);
        })
        .await
    }

    fn update_job(&self, id: &str, f: impl FnOnce(&mut Job)) {
        if let Some(j) = self.jobs().iter_mut().find(|j| j.track.id == id) {
            f(j);
        }
    }

    async fn cache_cover(&self, track: &DownloadTrack) -> (bool, String, String) {
        let keep = (false, track.color.clone(), track.secondary_color.clone());
        let Ok(bytes) = yimusic_core::cover::fetch_cover(&self.cover_http, &track.cover).await
        else {
            return keep;
        };
        let Ok(Ok((jpeg, (c1, c2)))) = tauri::async_runtime::spawn_blocking(move || {
            yimusic_core::cover::offline_cover_jpeg(&bytes)
        })
        .await
        else {
            return keep;
        };
        let path = self.lib().cover_path(&track.id);
        if write_atomic(&path, &jpeg).is_err() {
            return keep;
        }
        if track.color.is_empty() {
            (true, c1, c2)
        } else {
            (true, track.color.clone(), track.secondary_color.clone())
        }
    }

    async fn cache_lyrics(&self, app: &AppHandle, track: &DownloadTrack) -> bool {
        let state = app.state::<AppState>();
        let external = state.lock().lyrics_external();
        let data = state
            .ytm
            .lyrics(
                &track.id,
                &track.title,
                &track.artist,
                &track.album,
                track.duration as f64,
                external,
            )
            .await;
        self.lib().write_lyrics(&track.id, &data)
    }
}

pub(crate) fn remove_dir_now(dir: &std::path::Path) -> bool {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

pub(crate) fn remove_dir_soon(dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        for _ in 0..20 {
            if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        tracing::warn!("não foi possível apagar {}", dir.display());
    });
}

fn respond(status: StatusCode, mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .unwrap_or_default()
}

fn plain(status: StatusCode) -> Response<Vec<u8>> {
    respond(
        status,
        "text/plain",
        status.canonical_reason().unwrap_or("").as_bytes().to_vec(),
    )
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key && !v.is_empty()).then_some(v)
    })
}

fn token_matches(expected: Option<&str>, provided: Option<&str>) -> bool {
    match (expected, provided) {
        (Some(a), Some(b)) => {
            a.len() == b.len()
                && a.bytes()
                    .zip(b.bytes())
                    .fold(0u8, |acc, (x, y)| acc | (x ^ y))
                    == 0
        }
        _ => false,
    }
}

/// Origem declarada precisa ser local quando existe; WebView2 pode omitir
/// `Origin`/`Referer` em navegação direta do protocolo.
fn origin_allowed(headers: &tauri::http::HeaderMap) -> bool {
    let value = headers
        .get("origin")
        .or_else(|| headers.get("referer"))
        .and_then(|v| v.to_str().ok());
    let Some(value) = value else {
        return true;
    };
    if value.eq_ignore_ascii_case("null") {
        return true;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let host = url.host_str().unwrap_or("");
    host == "yimusic-media.localhost"
        || host == "tauri.localhost"
        || (cfg!(debug_assertions) && (host == "localhost" || host == "127.0.0.1"))
}

fn is_media_origin(headers: &tauri::http::HeaderMap) -> bool {
    let value = headers
        .get("origin")
        .or_else(|| headers.get("referer"))
        .and_then(|v| v.to_str().ok());
    let Some(value) = value else {
        return true;
    };
    if value.eq_ignore_ascii_case("null") {
        return true;
    }
    Url::parse(value)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .is_some_and(|host| host == "yimusic-media.localhost")
}

fn media_window_label(label: &str) -> bool {
    label.starts_with(player::LABEL_PREFIX)
}

pub fn handle_media(app: &AppHandle, label: &str, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    if app.state::<AppState>().lock().is_locked() {
        return plain(StatusCode::FORBIDDEN);
    }
    let is_player = media_window_label(label);
    if !is_player && label != MAIN_WINDOW {
        return plain(StatusCode::FORBIDDEN);
    }
    let uri = req.uri();
    let path = uri.path();
    let d = app.state::<Downloads>();

    if let Some(id) = path.strip_prefix("/cover/") {
        // TAU-03: capas só para a UI local; a página remota do player não
        // recebe nem o token nem o caminho de capa.
        if label != MAIN_WINDOW || !origin_allowed(req.headers()) {
            return plain(StatusCode::FORBIDDEN);
        }
        if !is_video_id(id) {
            return plain(StatusCode::NOT_FOUND);
        }
        let file = d.lib().cover_path(id);
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        if size == 0 || size > 4 * 1024 * 1024 {
            return plain(StatusCode::NOT_FOUND);
        }
        return match std::fs::read(&file) {
            Ok(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "image/jpeg")
                .header("Cache-Control", "private, max-age=3600")
                .header("X-Content-Type-Options", "nosniff")
                .body(bytes)
                .unwrap_or_default(),
            Err(_) => plain(StatusCode::NOT_FOUND),
        };
    }
    if !is_player {
        return plain(StatusCode::FORBIDDEN);
    }
    if path != "/player" && !path.starts_with("/audio/") {
        return plain(StatusCode::NOT_FOUND);
    }
    let query = uri.query().unwrap_or("");
    let token = query_value(query, "t");
    let expected = app.state::<Player>().media_token(label);
    if !token_matches(expected.as_deref(), token) || !is_media_origin(req.headers()) {
        return plain(StatusCode::FORBIDDEN);
    }
    if path == "/player" {
        let id = query_value(query, "v")
            .filter(|id| is_video_id(id))
            .unwrap_or("");
        let lib = d.lib();
        return match lib.audio_file(id) {
            Some((_, e)) => respond(
                StatusCode::OK,
                "text/html; charset=utf-8",
                offline_player_html(e, token.unwrap_or("")).into_bytes(),
            ),
            None => plain(StatusCode::NOT_FOUND),
        };
    }
    let Some(id) = path.strip_prefix("/audio/").filter(|id| is_video_id(id)) else {
        return plain(StatusCode::NOT_FOUND);
    };
    let found = {
        let lib = d.lib();
        let found = lib.audio_file(id).map(|(p, e)| (p, e.mime()));
        if found.is_some() {
            d.note_served(id);
        }
        found
    };
    let Some((file, mime)) = found else {
        return plain(StatusCode::NOT_FOUND);
    };
    let total = std::fs::metadata(&file).map_or(0, |m| m.len());
    if total == 0 {
        return plain(StatusCode::NOT_FOUND);
    }
    let range = req.headers().get("range").and_then(|v| v.to_str().ok());
    let slice = plan_media_slice(range, total);
    if slice.status == 416 {
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header("Content-Range", format!("bytes */{total}"))
            .body(Vec::new())
            .unwrap_or_default();
    }
    let Ok(buf) = read_slice(&file, slice.start, slice.end) else {
        return plain(StatusCode::INTERNAL_SERVER_ERROR);
    };
    if buf.is_empty() {
        return plain(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let mut res = Response::builder()
        .status(if slice.status == 200 {
            StatusCode::OK
        } else {
            StatusCode::PARTIAL_CONTENT
        })
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", buf.len().to_string())
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store");
    if slice.status == 206 {
        let Some(range) = content_range_header(slice.start, buf.len(), total) else {
            return plain(StatusCode::INTERNAL_SERVER_ERROR);
        };
        res = res.header("Content-Range", range);
    }
    res.body(buf).unwrap_or_default()
}

struct MediaJob {
    app: AppHandle,
    label: String,
    req: Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
}

const MEDIA_WORKERS: usize = 4;
const MEDIA_QUEUE: usize = 16;

fn media_pool() -> &'static mpsc::SyncSender<MediaJob> {
    static POOL: OnceLock<mpsc::SyncSender<MediaJob>> = OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<MediaJob>(MEDIA_QUEUE);
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..MEDIA_WORKERS {
            let rx = Arc::clone(&rx);
            std::thread::spawn(move || loop {
                let job = {
                    let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                    match guard.recv() {
                        Ok(job) => job,
                        Err(_) => return,
                    }
                };
                let res = handle_media(&job.app, &job.label, &job.req);
                job.responder.respond(res);
            });
        }
        tx
    })
}

/// TAU-03: fila com limite rígido. Requisições em excesso recebem 503 sem
/// criar thread nova (antes cada pedido da página remota abria uma thread).
pub fn queue_media(
    app: AppHandle,
    label: String,
    req: Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let job = MediaJob {
        app,
        label,
        req,
        responder,
    };
    if let Err(err) = media_pool().try_send(job) {
        tracing::warn!("yimusic-media: fila cheia; requisição recusada");
        match err {
            mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job) => job
                .responder
                .respond(plain(StatusCode::SERVICE_UNAVAILABLE)),
        }
    }
}

fn guard(window: &WebviewWindow, state: &AppState, command: &'static str) -> CmdResult<()> {
    if window.label() != MAIN_WINDOW {
        return Err(AppError::new("forbidden", "Janela não autorizada."));
    }
    crate::auth::ensure_unlocked(state)?;
    if !state.rate.allow(command) {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    Ok(())
}

fn video_id(id: &str) -> CmdResult<()> {
    if is_video_id(id) {
        Ok(())
    } else {
        Err(AppError::invalid())
    }
}

fn track_list(tracks: Value) -> CmdResult<Vec<Value>> {
    match tracks {
        Value::Array(list) => Ok(list),
        one @ Value::Object(_) => Ok(vec![one]),
        _ => Err(AppError::invalid()),
    }
}

fn clamp_quota(gb: f64) -> Option<u64> {
    if !gb.is_finite() || gb < 0.0 {
        return None;
    }
    Some((gb.floor() as u64).min(1024))
}

#[tauri::command]
pub fn downloads_list(
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
) -> CmdResult<DlState> {
    guard(&window, &state, "downloads_list")?;
    // `d.state()`/`lib()` reabre a biblioteca no destino local quando a
    // migração em background termina.
    Ok(d.state())
}

#[tauri::command]
pub fn downloads_add(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
    tracks: Value,
) -> CmdResult<AddResult> {
    guard(&window, &state, "downloads_add")?;
    let _write = d.begin_write()?;
    let list = track_list(tracks)?;
    Ok(d.enqueue(&app, &list))
}

#[tauri::command]
pub fn downloads_remove(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
    id: String,
) -> CmdResult<DlState> {
    guard(&window, &state, "downloads_remove")?;
    video_id(&id)?;
    let _write = d.begin_write()?;
    d.remove(&app, &id);
    Ok(d.state())
}

#[tauri::command]
pub fn downloads_cancel(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
    id: String,
) -> CmdResult<DlState> {
    guard(&window, &state, "downloads_cancel")?;
    if id != "all" {
        video_id(&id)?;
    }
    d.cancel(&app, &id);
    Ok(d.state())
}

#[tauri::command]
pub fn downloads_clear(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
) -> CmdResult<DlState> {
    guard(&window, &state, "downloads_clear")?;
    let _write = d.begin_write()?;
    d.clear(&app);
    Ok(d.state())
}

#[tauri::command]
pub fn downloads_lyrics(
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
    id: String,
) -> CmdResult<Option<LyricsData>> {
    guard(&window, &state, "downloads_lyrics")?;
    video_id(&id)?;
    Ok(d.lyrics(&id))
}

#[tauri::command]
pub fn downloads_set_quota(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    d: State<'_, Downloads>,
    gb: f64,
) -> CmdResult<Value> {
    guard(&window, &state, "downloads_set_quota")?;
    let _write = d.begin_write()?;
    let gb = clamp_quota(gb).ok_or_else(AppError::invalid)?;
    // DAT-25-04: o `refresh` da UI manda a cota a cada desbloqueio; sem
    // mudança não há o que aplicar nem varrer.
    if d.quota_gb.swap(gb, Ordering::Relaxed) == gb {
        return Ok(json!({ "applied": false }));
    }
    d.apply_quota(&app);
    d.emit_state(&app);
    Ok(json!({ "applied": true }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedLyrics {
    format: &'static str,
    file_name: String,
    content: String,
}

#[tauri::command]
pub async fn downloads_export_lyrics(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    video_id: String,
    title: String,
    artist: String,
    offset: Option<f64>,
) -> CmdResult<Option<ExportedLyrics>> {
    guard(&window, &state, "downloads_export_lyrics")?;
    drop(app.state::<Downloads>().begin_write()?);
    self::video_id(&video_id)?;
    let title = yimusic_core::service::clean_text(&title, 200);
    let artist = yimusic_core::service::clean_text(&artist, 200);
    let shift = offset
        .filter(|o| o.is_finite())
        .unwrap_or(0.0)
        .clamp(-10.0, 10.0);
    let d = app.state::<Downloads>();
    let data = match d.lyrics(&video_id) {
        Some(data) => data,
        None => {
            let external = state.lock().lyrics_external();
            let data = state
                .ytm
                .lyrics(&video_id, &title, &artist, "", 0.0, external)
                .await;
            let _write = d.begin_write()?;
            let lib = d.lib();
            if lib.write_lyrics(&video_id, &data) {
                drop(lib);
                let mut lib = d.lib();
                lib.set_has_lyrics(&video_id);
                if let Err(e) = lib.flush() {
                    tracing::warn!("downloads: falha ao gravar índice com letras: {e}");
                }
                drop(lib);
                d.library_changed();
            }
            data
        }
    };
    if data.lines.is_empty() {
        return Ok(None);
    }
    let safe = safe_file_stem(&title, &video_id);
    let (format, content) = if data.synced {
        ("lrc", serialize_lrc(&data.lines, &title, &artist, shift))
    } else {
        let lines: Vec<String> = data
            .lines
            .iter()
            .map(|l| l.text.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        ("txt", lines.join("\r\n") + "\r\n")
    };
    Ok(Some(ExportedLyrics {
        format,
        file_name: format!("{safe}.{format}"),
        content,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn queue_restore_skips_downloaded_duplicates_and_junk() {
        let raw = vec![
            json!({ "id": "aaaaaaaaaaa", "title": "A" }),
            json!({ "id": "aaaaaaaaaaa", "title": "A de novo" }),
            json!({ "id": "bbbbbbbbbbb", "title": "B" }),
            json!({ "id": "../../etc", "title": "lixo" }),
            json!("não é objeto"),
        ];
        let restored = restorable_tracks(&raw, |id| id == "bbbbbbbbbbb");
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].id, "aaaaaaaaaaa");
        // O que o persist grava volta pelo mesmo caminho.
        let saved = serde_json::to_value(&restored).unwrap();
        let again = restorable_tracks(saved.as_array().unwrap(), |_| false);
        assert_eq!(again, restored);
    }

    #[test]
    fn recently_served_audio_is_protected_for_a_window() {
        let now = Instant::now();
        let mut served = std::collections::HashMap::new();
        served.insert("aaaaaaaaaaa".to_owned(), now);
        served.insert("bbbbbbbbbbb".to_owned(), now - Duration::from_secs(700));
        let ids = recent_ids(&served, now, SERVED_PROTECT);
        assert_eq!(ids, vec!["aaaaaaaaaaa".to_owned()]);
    }

    #[test]
    fn progress_payload_has_no_tracks() {
        let payload = DownloadsProgress {
            queue: Vec::new(),
            total_bytes: 3,
            downloaded_count: 2,
        };
        let value = serde_json::to_value(payload).unwrap();
        assert_eq!(value["totalBytes"], 3);
        assert_eq!(value["downloadedCount"], 2);
        assert!(value.get("tracks").is_none());
        assert!(value["queue"].is_array());
    }

    #[test]
    fn serialized_tracks_payload_is_array() {
        let tracks = vec![yimusic_core::downloads::PublicTrack {
            id: "dQw4w9WgXcQ".into(),
            title: "T".into(),
            artist: "A".into(),
            artists: Vec::new(),
            album: String::new(),
            duration: 1,
            cover: String::new(),
            color: String::new(),
            secondary_color: String::new(),
            bytes: 1,
            has_lyrics: false,
            downloaded_at: 1,
            offline_ready: true,
        }];
        let raw = serde_json::value::to_raw_value(&tracks).unwrap();
        let state = DlState {
            tracks: Arc::new(raw),
            queue: Vec::new(),
            total_bytes: 1,
            migration: MigrationProgress::default(),
        };
        let value = serde_json::to_value(state).unwrap();
        assert_eq!(value["tracks"][0]["id"], "dQw4w9WgXcQ");
        assert_eq!(value["totalBytes"], 1);
    }

    #[test]
    fn video_ids_are_validated() {
        assert!(video_id("dQw4w9WgXcQ").is_ok());
        for bad in [
            "",
            "curto",
            "dQw4w9WgXc",
            "dQw4w9WgXcQx",
            "../etc/passwd",
            "id com espaço",
        ] {
            let err = video_id(bad).unwrap_err();
            assert_eq!(err.code, "invalid", "{bad:?}");
        }
    }

    #[test]
    fn downloads_add_accepts_array_object_and_rejects_scalars() {
        let one = json!({ "id": "dQw4w9WgXcQ" });
        assert_eq!(track_list(one.clone()).unwrap(), vec![one.clone()]);
        assert_eq!(track_list(json!([one])).unwrap().len(), 1);
        for bad in [json!(null), json!("id"), json!(42), json!(true)] {
            assert_eq!(track_list(bad).unwrap_err().code, "invalid");
        }
    }

    #[test]
    fn media_tokens_and_routes_are_window_scoped() {
        assert_eq!(query_value("v=abc&t=deadbeef", "t"), Some("deadbeef"));
        assert_eq!(query_value("v=abc&t=", "t"), None);
        assert_eq!(query_value("v=abc", "t"), None);
        assert!(token_matches(Some("abc"), Some("abc")));
        assert!(!token_matches(Some("abc"), Some("abd")));
        assert!(!token_matches(Some("abc"), None));
        assert!(!token_matches(None, Some("abc")));
        assert!(media_window_label("player-1"));
        assert!(!media_window_label("main"));
    }

    #[test]
    fn media_origin_rejects_remote_page() {
        let mut local = tauri::http::HeaderMap::new();
        local.insert("origin", "http://yimusic-media.localhost".parse().unwrap());
        assert!(is_media_origin(&local));
        let mut remote = tauri::http::HeaderMap::new();
        remote.insert("origin", "https://music.youtube.com".parse().unwrap());
        assert!(!is_media_origin(&remote));
        let empty = tauri::http::HeaderMap::new();
        assert!(is_media_origin(&empty));
        assert!(origin_allowed(&empty));
        assert!(!origin_allowed(&remote));
    }

    fn write_library(root: &std::path::Path, ids: &[&str]) {
        std::fs::create_dir_all(root.join("audio")).unwrap();
        std::fs::create_dir_all(root.join("covers")).unwrap();
        std::fs::create_dir_all(root.join("lyrics")).unwrap();
        let tracks: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| {
                serde_json::json!({
                    "id": id,
                    "title": id,
                    "ext": "webm",
                    "bytes": 5,
                    "downloadedAt": 1
                })
            })
            .collect();
        std::fs::write(
            root.join("index.json"),
            serde_json::json!({"version": 1, "tracks": tracks}).to_string(),
        )
        .unwrap();
        for id in ids {
            std::fs::write(root.join("audio").join(format!("{id}.webm")), b"audio").unwrap();
            std::fs::write(root.join("covers").join(format!("{id}.jpg")), b"img").unwrap();
            std::fs::write(root.join("lyrics").join(format!("{id}.json")), b"{}").unwrap();
        }
    }

    #[test]
    fn stale_marker_is_revalidated_and_migration_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("local");
        let data = dir.path().join("roaming");
        write_library(&data.join("downloads"), &["aaaaaaaaaaa"]);
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join(MIGRATED_MARKER), b"1").unwrap();
        // Destino ausente + marcador + legado válido: marcador deve cair.
        let plan = plan_library(&local, &data);
        assert_eq!(plan.dir, data.join("downloads"));
        assert!(plan.migration.is_some());
        assert!(plan.cleanup_legacy.is_none());
        assert!(!local.join(MIGRATED_MARKER).exists());

        // Destino incompleto (só parte dos áudios): também remigra.
        let partial = local.join("downloads");
        std::fs::create_dir_all(partial.join("audio")).unwrap();
        std::fs::write(partial.join("index.json"), b"{}").unwrap();
        std::fs::write(local.join(MIGRATED_MARKER), b"1").unwrap();
        let plan = plan_library(&local, &data);
        assert_eq!(plan.dir, data.join("downloads"));
        assert!(plan.migration.is_some());
        assert!(!local.join(MIGRATED_MARKER).exists());
    }

    #[test]
    fn marker_is_written_only_with_valid_destination() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("local");
        let data = dir.path().join("roaming");
        write_library(&data.join("downloads"), &["aaaaaaaaaaa"]);
        // Sem marcador e sem destino: abre legado e agenda migração; não marca.
        let plan = plan_library(&local, &data);
        assert_eq!(plan.dir, data.join("downloads"));
        assert!(plan.migration.is_some());
        assert!(!local.join(MIGRATED_MARKER).exists());

        // Destino completo sem marcador: valida, aceita e grava o marcador.
        write_library(&local.join("downloads"), &["aaaaaaaaaaa"]);
        let plan = plan_library(&local, &data);
        assert_eq!(plan.dir, local.join("downloads"));
        assert!(plan.migration.is_none());
        assert_eq!(plan.cleanup_legacy, Some(data.join("downloads")));
        assert!(local.join(MIGRATED_MARKER).exists());
    }

    #[test]
    fn migration_copy_keeps_legacy_until_swap() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        write_library(&legacy, &["aaaaaaaaaaa"]);
        assert!(stage_library_copy(&legacy, &target).unwrap());
        assert!(migration_complete(&legacy, &target));
        // A cópia sozinha não remove o legado; o swap deve ocorrer antes.
        assert!(legacy.exists());
        std::fs::remove_dir_all(&legacy).unwrap();
        assert!(!legacy.exists());
    }

    #[test]
    fn writes_are_rejected_while_migrating() {
        assert!(ensure_not_migrating(false).is_ok());
        let err = ensure_not_migrating(true).unwrap_err();
        assert_eq!(err.code, "migration");
        assert!(err.message.contains("migrando"));
    }

    #[test]
    fn quota_is_finite_positive_and_capped() {
        assert_eq!(clamp_quota(0.0), Some(0));
        assert_eq!(clamp_quota(1.9), Some(1));
        assert_eq!(clamp_quota(1024.0), Some(1024));
        assert_eq!(clamp_quota(1025.0), Some(1024));
        assert_eq!(clamp_quota(-0.1), None);
        assert_eq!(clamp_quota(f64::NAN), None);
        assert_eq!(clamp_quota(f64::INFINITY), None);
    }
}
