use std::collections::HashSet;
use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use yimusic_types::{store_keys, AppError, Track};

use crate::bridge;
use crate::toast::{Kind, Toasts};

pub const QUOTA_OPTIONS: [u64; 5] = [10, 20, 50, 100, 0];
const DEFAULT_QUOTA_GB: u64 = 10;
const AUTO_AFTER_MS: i32 = 20_000;
/// Cada IPC `downloads_add` leva no máximo este lote; listas grandes são
/// fatiadas e o resultado final informa “X de Y”.
pub const DOWNLOAD_BATCH: usize = 50;
/// O comando é limitado a 10 chamadas por 10 s no backend; espaçamos antes de
/// estourar a janela e repetimos com backoff se outra chamada consumir a cota.
const RATE_LIMIT_MAX: usize = 10;
const RATE_WINDOW_MS: i32 = 10_100;
const RATE_RETRY_MAX: u32 = 8;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub status: String,
    pub progress: f64,
    pub received_bytes: u64,
    pub expected_bytes: u64,
    pub error: String,
    pub retrying: bool,
    pub retry_attempt: u32,
    pub retry_total: u32,
    pub retry_in_seconds: u64,
}

impl QueueItem {
    pub fn percent(&self) -> u32 {
        (self.progress * 100.0).round().clamp(0.0, 100.0) as u32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Migration {
    pub running: bool,
    pub done: bool,
    pub borrowed: bool,
    pub copied: u64,
    pub error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DlState {
    pub tracks: Vec<Track>,
    pub queue: Vec<QueueItem>,
    pub total_bytes: u64,
    pub migration: Migration,
}

/// Forma leve combinada com o Lote 3A (`downloads:progress`): sem tracks.
/// Campos opcionais mantêm a UI defensiva se o evento ainda não existir.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DlProgress {
    pub queue: Option<Vec<QueueItem>>,
    pub total_bytes: Option<u64>,
    pub downloaded_count: Option<usize>,
}

impl DlState {
    /// Mudanças que exigem novo diff da biblioteca/fila: ids, status e erros.
    /// Progresso, contagem regressiva e bytes ficam no sinal leve de progresso.
    fn same_structure(&self, other: &Self) -> bool {
        self.total_bytes == other.total_bytes
            && self.migration.running == other.migration.running
            && self.migration.done == other.migration.done
            && self.migration.borrowed == other.migration.borrowed
            && self.migration.error == other.migration.error
            && self.tracks.len() == other.tracks.len()
            && self.tracks.iter().zip(&other.tracks).all(|(a, b)| {
                a.id == b.id && a.title == b.title && a.cover == b.cover && a.artist == b.artist
            })
            && self.queue.len() == other.queue.len()
            && self.queue.iter().zip(&other.queue).all(|(a, b)| {
                a.id == b.id
                    && a.title == b.title
                    && a.cover == b.cover
                    && a.status == b.status
                    && a.error == b.error
                    && a.retrying == b.retrying
                    && a.retry_attempt == b.retry_attempt
                    && a.retry_total == b.retry_total
            })
    }
}

#[derive(Deserialize)]
struct AddResult {
    added: usize,
    state: DlState,
}

#[derive(Clone, Copy)]
pub struct Downloads {
    pub state: Signal<Rc<DlState>>,
    pub progress: Signal<Rc<Vec<QueueItem>>>,
    pub total_bytes: Signal<u64>,
    pub downloaded_count: Signal<usize>,
    pub ids: Signal<HashSet<String>>,
    pub queued: Signal<HashSet<String>>,
    pub loading: Signal<bool>,
    pub error: Signal<Option<AppError>>,
    pub auto: Signal<bool>,
    pub quota_gb: Signal<u64>,
    /// DAT-25-03: apagadas pela cota nesta sessão; o download automático não
    /// as busca de novo (o manual continua livre).
    pub evicted: Signal<HashSet<String>>,
    pending: Signal<Option<DlState>>,
    flush_scheduled: Signal<bool>,
    toasts: Toasts,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Evicted {
    ids: Vec<String>,
    quota_gb: u64,
}

fn evicted_message(count: usize, quota_gb: u64) -> String {
    let what = if count == 1 {
        "1 faixa baixada foi removida".to_owned()
    } else {
        format!("{count} faixas baixadas foram removidas")
    };
    format!("{what} para caber no limite de {quota_gb} GB")
}

fn persist(key: &'static str, value: Value) {
    spawn_forever(async move {
        let _ = bridge::invoke::<_, ()>("store_set", &json!({ "key": key, "value": value })).await;
    });
}

pub fn format_bytes(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let f = n as f64;
    if n == 0 {
        "0 MB".into()
    } else if f < MB {
        format!("{} KB", (f / 1024.0).round().max(1.0))
    } else if f < MB * 1024.0 {
        format!("{:.1} MB", f / MB).replace('.', ",")
    } else {
        format!("{:.2} GB", f / (MB * 1024.0)).replace('.', ",")
    }
}

/// Só mostra "nenhuma música baixada" quando a carga terminou sem erro.
pub fn should_show_empty(loading: bool, failed: bool, total: usize, queue_empty: bool) -> bool {
    !loading && !failed && total == 0 && queue_empty
}

/// Rótulo do card “Downloads Offline” da biblioteca, com número e tamanho reais.
pub fn offline_summary(count: usize, bytes: u64) -> String {
    match count {
        0 => "Nenhuma faixa salva".into(),
        1 => format!("1 faixa salva • {}", format_bytes(bytes)),
        n => format!("{n} faixas salvas • {}", format_bytes(bytes)),
    }
}

/// Feedback final de um envio fatiado: nunca promete mais do que entrou na fila.
pub fn download_many_feedback(
    added: usize,
    total: usize,
    skipped: usize,
    failed: usize,
    label: &str,
) -> (String, Kind) {
    let s = if added == 1 { "" } else { "s" };
    if added == 0 && failed >= total {
        (
            format!("Falha ao enfileirar {failed} de {total} músicas de {label}"),
            Kind::Error,
        )
    } else if added == 0 && failed > 0 {
        let skipped_note = if skipped > 0 {
            format!("; {skipped} já estavam baixadas ou na fila")
        } else {
            String::new()
        };
        (
            format!("Falha ao enfileirar {failed} de {total} músicas de {label}{skipped_note}"),
            Kind::Error,
        )
    } else if added == 0 {
        (
            "Todas as músicas já estão baixadas ou na fila".into(),
            Kind::Info,
        )
    } else if added == total {
        (
            format!("{added} música{s} de {label} adicionada{s} aos downloads"),
            Kind::Success,
        )
    } else {
        let mut rest = Vec::new();
        if skipped > 0 {
            rest.push(format!("{skipped} já estavam baixadas ou na fila"));
        }
        if failed > 0 {
            rest.push(format!("{failed} falharam"));
        }
        (
            format!(
                "{added} de {total} músicas de {label} adicionadas aos downloads ({})",
                rest.join(", ")
            ),
            Kind::Info,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchOutcome {
    Added(usize),
    RateLimited,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchStep {
    Send { start: usize, len: usize },
    Sleep(i32),
    Done,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct BatchReport {
    added: usize,
    skipped: usize,
    failed: usize,
    retries: u32,
}

/// Backoff exponencial para `rate_limited`: 500 ms, 1 s, 2 s, 4 s, 8 s…
fn retry_delay_ms(attempt: u32) -> i32 {
    let exp = attempt.saturating_sub(1).min(4);
    500_i32.saturating_mul(1 << exp).min(8_000)
}

/// Máquina de estados síncrona do envio em lotes. O chamador assíncrono só
/// executa `Send`/`Sleep`, o que deixa o espaçamento e o retry testáveis.
struct BatchDriver {
    total: usize,
    cursor: usize,
    attempt: u32,
    sent_in_window: usize,
    in_flight: Option<(usize, usize)>,
    pending_sleep: Option<i32>,
    report: BatchReport,
}

impl BatchDriver {
    fn new(total: usize) -> Self {
        Self {
            total,
            cursor: 0,
            attempt: 0,
            sent_in_window: 0,
            in_flight: None,
            pending_sleep: None,
            report: BatchReport::default(),
        }
    }

    fn next(&mut self) -> BatchStep {
        if let Some(ms) = self.pending_sleep.take() {
            return BatchStep::Sleep(ms);
        }
        if self.cursor >= self.total {
            return BatchStep::Done;
        }
        if self.sent_in_window >= RATE_LIMIT_MAX {
            self.sent_in_window = 0;
            return BatchStep::Sleep(RATE_WINDOW_MS);
        }
        let len = DOWNLOAD_BATCH.min(self.total - self.cursor);
        self.in_flight = Some((self.cursor, len));
        BatchStep::Send {
            start: self.cursor,
            len,
        }
    }

    fn record(&mut self, outcome: BatchOutcome) {
        let Some((start, len)) = self.in_flight.take() else {
            return;
        };
        debug_assert_eq!(start, self.cursor);
        match outcome {
            BatchOutcome::Added(n) => {
                let n = n.min(len);
                self.report.added += n;
                self.report.skipped += len - n;
                self.cursor += len;
                self.attempt = 0;
                self.sent_in_window += 1;
            }
            BatchOutcome::RateLimited => {
                self.report.retries += 1;
                self.attempt += 1;
                self.sent_in_window = 0;
                if self.attempt > RATE_RETRY_MAX {
                    self.report.failed += len;
                    self.cursor += len;
                    self.attempt = 0;
                } else {
                    self.pending_sleep = Some(retry_delay_ms(self.attempt));
                }
            }
            BatchOutcome::Failed => {
                self.report.failed += len;
                self.cursor += len;
                self.attempt = 0;
                self.sent_in_window += 1;
            }
        }
    }

    fn report(&self) -> &BatchReport {
        &self.report
    }
}

impl Downloads {
    pub fn new(toasts: Toasts) -> Self {
        Self {
            state: Signal::new(Rc::new(DlState::default())),
            progress: Signal::new(Rc::new(Vec::new())),
            total_bytes: Signal::new(0),
            downloaded_count: Signal::new(0),
            ids: Signal::new(HashSet::new()),
            queued: Signal::new(HashSet::new()),
            loading: Signal::new(true),
            error: Signal::new(None),
            auto: Signal::new(false),
            quota_gb: Signal::new(DEFAULT_QUOTA_GB),
            evicted: Signal::new(HashSet::new()),
            pending: Signal::new(None),
            flush_scheduled: Signal::new(false),
            toasts,
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        self.auto
            .set(state.get(store_keys::AUTO_DOWNLOAD) == Some(&Value::Bool(true)));
        let quota = state
            .get(store_keys::DOWNLOADS_QUOTA_GB)
            .and_then(Value::as_u64)
            .filter(|n| *n <= 1024)
            .unwrap_or(DEFAULT_QUOTA_GB);
        self.quota_gb.set(quota);
    }

    pub fn install(self) {
        spawn_forever(async move {
            let _ =
                bridge::listen_forever("downloads:state", move |s: DlState| self.receive(s)).await;
        });
        spawn_forever(async move {
            let _ = bridge::listen_forever("downloads:progress", move |p: Option<DlProgress>| {
                if let Some(p) = p {
                    self.receive_progress(p);
                }
            })
            .await;
        });
        spawn_forever(async move {
            let _ = bridge::listen_forever("downloads:evicted", move |e: Evicted| {
                self.receive_evicted(e)
            })
            .await;
        });
    }

    fn receive_evicted(mut self, e: Evicted) {
        if e.ids.is_empty() {
            return;
        }
        self.evicted.write().extend(e.ids.iter().cloned());
        self.toasts
            .show(evicted_message(e.ids.len(), e.quota_gb), Kind::Info);
    }

    pub fn refresh(mut self) {
        let gb = *self.quota_gb.peek();
        self.loading.set(true);
        spawn_forever(async move {
            let _ = bridge::invoke::<_, Value>("downloads_set_quota", &json!({ "gb": gb })).await;
            match bridge::invoke0::<DlState>("downloads_list").await {
                Ok(s) => {
                    self.error.set(None);
                    self.commit(s);
                }
                Err(e) => self.error.set(Some(e)),
            }
            self.loading.set(false);
        });
    }

    fn receive(mut self, next: DlState) {
        if !self.state.peek().same_structure(&next) {
            self.commit(next);
            return;
        }
        self.pending.set(Some(next));
        if !*self.flush_scheduled.peek() {
            self.flush_scheduled.set(true);
            spawn_forever(async move {
                crate::dom::sleep_ms(500).await;
                self.flush_scheduled.set(false);
                let pending = self.pending.write().take();
                if let Some(pending) = pending {
                    self.commit_progress(pending.queue);
                }
            });
        }
    }
    fn receive_progress(mut self, progress: DlProgress) {
        // Evento leve do Lote 3A: não traz tracks e nunca compara a biblioteca.
        if let Some(queue) = progress.queue {
            let queued: HashSet<String> = queue.iter().map(|q| q.id.clone()).collect();
            if *self.queued.peek() != queued {
                self.queued.set(queued);
            }
            self.commit_progress(queue);
        }
        if let Some(total) = progress.total_bytes {
            if *self.total_bytes.peek() != total {
                self.total_bytes.set(total);
            }
        }
        if let Some(count) = progress.downloaded_count {
            if *self.downloaded_count.peek() != count {
                self.downloaded_count.set(count);
            }
        }
    }

    fn commit_progress(mut self, queue: Vec<QueueItem>) {
        let queue = Rc::new(queue);
        if **self.progress.peek() != *queue {
            self.progress.set(queue);
        }
    }

    fn commit(mut self, s: DlState) {
        self.pending.set(None);
        self.error.set(None);
        let ids: HashSet<String> = s.tracks.iter().map(|t| t.id.clone()).collect();
        let queued: HashSet<String> = s.queue.iter().map(|q| q.id.clone()).collect();
        if *self.ids.peek() != ids {
            self.ids.set(ids);
        }
        if *self.queued.peek() != queued {
            self.queued.set(queued);
        }
        if *self.total_bytes.peek() != s.total_bytes {
            self.total_bytes.set(s.total_bytes);
        }
        if *self.downloaded_count.peek() != s.tracks.len() {
            self.downloaded_count.set(s.tracks.len());
        }
        self.commit_progress(s.queue.clone());
        self.state.set(Rc::new(s));
    }

    pub fn is_downloaded(&self, id: &str) -> bool {
        !id.is_empty() && self.ids.read().contains(id)
    }

    pub fn is_queued(&self, id: &str) -> bool {
        !id.is_empty() && self.queued.read().contains(id)
    }

    pub fn download(self, track: Track, silent: bool) {
        if track.id.is_empty() {
            return;
        }
        if self.ids.peek().contains(&track.id) {
            if !silent {
                self.toasts.show("Esta música já está baixada", Kind::Info);
            }
            return;
        }
        spawn_forever(async move {
            match bridge::invoke::<_, AddResult>("downloads_add", &json!({ "tracks": track })).await
            {
                Ok(r) => {
                    self.commit(r.state);
                    if !silent {
                        if r.added > 0 {
                            self.toasts.show(
                                format!("Baixando “{}” para ouvir offline", track.title),
                                Kind::Info,
                            );
                        } else {
                            self.toasts.show("Já está na fila de downloads", Kind::Info);
                        }
                    }
                }
                Err(e) if !silent => {
                    let msg = if e.message.is_empty() {
                        "Não foi possível iniciar o download".into()
                    } else {
                        e.message
                    };
                    self.toasts.show(msg, Kind::Error);
                }
                Err(_) => {}
            }
        });
    }

    pub fn download_many(self, tracks: Vec<Track>, label: String) {
        if tracks.is_empty() {
            return;
        }
        let total = tracks.len();
        spawn_forever(async move {
            if total > DOWNLOAD_BATCH {
                self.toasts.show(
                    format!("Enfileirando {total} músicas em lotes de {DOWNLOAD_BATCH}…"),
                    Kind::Info,
                );
            }
            let mut driver = BatchDriver::new(total);
            let mut last_state = None;
            loop {
                match driver.next() {
                    BatchStep::Sleep(ms) => crate::dom::sleep_ms(ms).await,
                    BatchStep::Send { start, len, .. } => {
                        let batch = &tracks[start..start + len];
                        let outcome = match bridge::invoke::<_, AddResult>(
                            "downloads_add",
                            &json!({ "tracks": batch }),
                        )
                        .await
                        {
                            Ok(r) => {
                                last_state = Some(r.state);
                                BatchOutcome::Added(r.added)
                            }
                            Err(e) if e.code == "rate_limited" => BatchOutcome::RateLimited,
                            Err(_) => BatchOutcome::Failed,
                        };
                        driver.record(outcome);
                    }
                    BatchStep::Done => break,
                }
            }
            if let Some(state) = last_state {
                self.commit(state);
            }
            let report = driver.report();
            let (message, kind) =
                download_many_feedback(report.added, total, report.skipped, report.failed, &label);
            self.toasts.show(message, kind);
        });
    }

    pub fn remove(self, id: String, title: String) {
        spawn_forever(async move {
            match bridge::invoke::<_, DlState>("downloads_remove", &json!({ "id": id })).await {
                Ok(s) => {
                    self.commit(s);
                    let msg = if title.is_empty() {
                        "Download removido".into()
                    } else {
                        format!("“{title}” removida dos downloads")
                    };
                    self.toasts.show(msg, Kind::Info);
                }
                Err(_) => self
                    .toasts
                    .show("Não foi possível remover o download", Kind::Error),
            }
        });
    }

    pub fn cancel(self, id: String) {
        spawn_forever(async move {
            if let Ok(s) =
                bridge::invoke::<_, DlState>("downloads_cancel", &json!({ "id": id })).await
            {
                self.commit(s);
                if id == "all" {
                    self.toasts.show("Fila de downloads cancelada", Kind::Info);
                }
            }
        });
    }

    pub async fn clear(self) {
        match bridge::invoke0::<DlState>("downloads_clear").await {
            Ok(s) => {
                let done = s.tracks.is_empty();
                self.commit(s);
                if done {
                    self.toasts
                        .show("Todos os downloads offline foram removidos", Kind::Info);
                } else {
                    self.toasts.show(
                        "Alguns downloads estão em uso e não foram removidos. Tente de novo.",
                        Kind::Error,
                    );
                }
            }
            Err(_) => self
                .toasts
                .show("Não foi possível limpar os downloads", Kind::Error),
        }
    }

    pub fn set_auto(mut self, on: bool) {
        self.auto.set(on);
        persist(store_keys::AUTO_DOWNLOAD, Value::Bool(on));
    }

    pub fn set_quota(mut self, gb: u64) {
        let gb = gb.min(1024);
        self.quota_gb.set(gb);
        persist(store_keys::DOWNLOADS_QUOTA_GB, json!(gb));
        spawn_forever(async move {
            let _ = bridge::invoke::<_, Value>("downloads_set_quota", &json!({ "gb": gb })).await;
        });
    }
}

#[component]
pub fn DownloadsSync() -> Element {
    let dl = use_context::<Downloads>();
    let player = use_context::<crate::state::Player>();
    use_effect(move || dl.refresh());
    let mut offline = player.offline;
    use_effect(move || offline.set(dl.ids.read().clone()));
    let auto = *dl.auto.read();
    let id = player.current.read().id.clone();
    let playing = *player.playing.read();
    // DAT-25-03: faixa apagada pela cota não volta pelo automático (loop
    // baixa → cota apaga → baixa).
    let known = dl.is_downloaded(&id) || dl.is_queued(&id) || dl.evicted.read().contains(&id);
    use_effect(use_reactive!(|(auto, id, playing, known)| {
        if !yimusic_types::containment::YOUTUBE_DOWNLOADS_ENABLED
            || !auto
            || !playing
            || !yimusic_types::is_video_id(&id)
            || known
        {
            return;
        }
        spawn(async move {
            crate::dom::sleep_ms(AUTO_AFTER_MS).await;
            let cur = player.current.peek().clone();
            if cur.id == id && *player.playing.peek() && *dl.auto.peek() {
                dl.download(cur, true);
            }
        });
    }));
    rsx! {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicted_event_and_message() {
        let e: Evicted =
            serde_json::from_str(r#"{"ids":["aaaaaaaaaaa","bbbbbbbbbbb"],"quotaGb":10}"#).unwrap();
        assert_eq!(e.ids.len(), 2);
        assert_eq!(e.quota_gb, 10);
        assert_eq!(
            evicted_message(2, 10),
            "2 faixas baixadas foram removidas para caber no limite de 10 GB"
        );
        assert_eq!(
            evicted_message(1, 5),
            "1 faixa baixada foi removida para caber no limite de 5 GB"
        );
    }

    #[test]
    fn migration_state_is_deserialized_and_affects_structure() {
        let state: DlState = serde_json::from_str(
            r#"{"tracks":[],"queue":[],"totalBytes":0,
                "migration":{"running":true,"done":false,"borrowed":true,"copied":0,"error":"x"}}"#,
        )
        .unwrap();
        assert!(state.migration.running && state.migration.borrowed);
        assert_eq!(state.migration.error, "x");
        let mut other = state.clone();
        assert!(state.same_structure(&other));
        other.migration.copied = 99;
        assert!(
            state.same_structure(&other),
            "contador de cópias é progresso, não estrutura"
        );
        other.migration.running = false;
        assert!(!state.same_structure(&other));
    }

    #[test]
    fn progress_only_does_not_change_structure() {
        let mut a: DlState = serde_json::from_str(
            r#"{"tracks":[],"queue":[{"id":"a","status":"downloading","progress":0.1,
                "receivedBytes":10,"expectedBytes":100,"retryInSeconds":7}],"totalBytes":0}"#,
        )
        .unwrap();
        let mut b = a.clone();
        b.queue[0].progress = 0.5;
        b.queue[0].received_bytes = 50;
        b.queue[0].retry_in_seconds = 3;
        assert!(
            a.same_structure(&b),
            "progresso puro não é mudança estrutural"
        );
        b.queue[0].status = "error".into();
        assert!(!a.same_structure(&b));
        a.queue[0].status = "done".into();
        assert!(!a.same_structure(&b));
    }

    #[test]
    fn progress_event_is_defensive_and_has_no_tracks() {
        let full: DlProgress = serde_json::from_str(
            r#"{"queue":[{"id":"a","status":"downloading","progress":0.5}],
                "totalBytes":2048,"downloadedCount":3}"#,
        )
        .unwrap();
        assert_eq!(full.queue.as_ref().map(Vec::len), Some(1));
        assert_eq!(full.total_bytes, Some(2048));
        assert_eq!(full.downloaded_count, Some(3));

        let empty: DlProgress = serde_json::from_str("{}").unwrap();
        assert!(empty.queue.is_none() && empty.total_bytes.is_none());
        assert!(empty.downloaded_count.is_none());
    }

    #[test]
    fn empty_state_is_not_shown_after_load_failure() {
        assert!(should_show_empty(false, false, 0, true));
        assert!(!should_show_empty(false, true, 0, true));
        assert!(!should_show_empty(true, false, 0, true));
        assert!(!should_show_empty(false, false, 2, true));
        assert!(!should_show_empty(false, false, 0, false));
    }

    #[test]
    fn offline_summary_has_real_count_and_size() {
        assert_eq!(offline_summary(0, 0), "Nenhuma faixa salva");
        assert_eq!(offline_summary(1, 1024), "1 faixa salva • 1 KB");
        assert_eq!(
            offline_summary(321, 3 * 1024 * 1024),
            "321 faixas salvas • 3,0 MB"
        );
    }

    #[test]
    fn download_many_reports_x_of_y() {
        let (ok, kind) = download_many_feedback(80, 80, 0, 0, "“Mix”");
        assert_eq!(kind, Kind::Success);
        assert!(ok.contains("80 música") && ok.contains("“Mix”"));

        let (partial, kind) = download_many_feedback(120, 200, 80, 0, "“Mix”");
        assert_eq!(kind, Kind::Info);
        assert!(partial.contains("120 de 200"));
        assert!(partial.contains("80 já estavam"));

        let (failed, kind) = download_many_feedback(0, 10, 0, 10, "“Mix”");
        assert_eq!(kind, Kind::Error);
        assert!(failed.contains("Falha ao enfileirar 10 de 10"));

        let (some_failed, kind) = download_many_feedback(0, 10, 6, 4, "“Mix”");
        assert_eq!(kind, Kind::Error);
        assert!(some_failed.contains("4 de 10"));

        let (queued, kind) = download_many_feedback(0, 10, 10, 0, "“Mix”");
        assert_eq!(kind, Kind::Info);
        assert!(queued.contains("já estão baixadas"));
    }

    #[test]
    fn retry_backoff_grows_and_caps() {
        assert_eq!(retry_delay_ms(1), 500);
        assert_eq!(retry_delay_ms(2), 1_000);
        assert_eq!(retry_delay_ms(3), 2_000);
        assert_eq!(retry_delay_ms(4), 4_000);
        assert_eq!(retry_delay_ms(5), 8_000);
        assert_eq!(retry_delay_ms(99), 8_000);
    }

    /// 600 faixas = 12 lotes: o driver espaça a janela e nada se perde.
    #[test]
    fn six_hundred_tracks_are_paced_without_loss() {
        let total = 600;
        let mut driver = BatchDriver::new(total);
        let mut clock = 0i32;
        let mut sent = 0;
        let mut sleeps = 0;
        loop {
            match driver.next() {
                BatchStep::Sleep(ms) => {
                    assert!(ms > 0);
                    clock += ms;
                    sleeps += 1;
                }
                BatchStep::Send { len, .. } => {
                    assert!(len <= DOWNLOAD_BATCH);
                    sent += len;
                    driver.record(BatchOutcome::Added(len));
                }
                BatchStep::Done => break,
            }
        }
        assert_eq!(sent, total);
        assert_eq!(driver.report().added, total);
        assert_eq!(driver.report().failed, 0);
        assert!(sleeps >= 1, "12 lotes precisam de uma pausa de janela");
        assert!(clock >= RATE_WINDOW_MS);
    }

    /// Servidor já cheio: o primeiro lote recebe 429, o backoff libera e os
    /// 600 itens seguem até o fim sem perder lote.
    #[test]
    fn rate_limited_batches_are_retried_without_loss() {
        let total = 600;
        let mut clock = 0i32;
        // Janela cheia em t=0 (10 chamadas feitas por outra ação).
        let mut hits: Vec<i32> = vec![0; RATE_LIMIT_MAX];
        let mut driver = BatchDriver::new(total);
        let mut accepted = 0;
        let mut rate_limited = 0;
        loop {
            match driver.next() {
                BatchStep::Sleep(ms) => clock += ms,
                BatchStep::Send { len, .. } => {
                    hits.retain(|t| clock - *t <= 10_000);
                    if hits.len() >= RATE_LIMIT_MAX {
                        rate_limited += 1;
                        driver.record(BatchOutcome::RateLimited);
                    } else {
                        hits.push(clock);
                        accepted += len;
                        driver.record(BatchOutcome::Added(len));
                    }
                }
                BatchStep::Done => break,
            }
        }
        let report = driver.report();
        assert!(rate_limited >= 1, "o mock precisa exercitar rate_limited");
        assert_eq!(accepted, total);
        assert_eq!(report.added, total);
        assert_eq!(report.failed, 0);
        assert!(report.retries >= 1);
    }
}
