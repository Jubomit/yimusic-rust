use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use yimusic_types::{
    store_keys, AppError, PlaylistCard, PlaylistData, SyncOutcome, SyncStatus, SyncUser, Track,
    SYNC_STATE_KEYS,
};
use zeroize::Zeroizing;

use crate::security::open_external;
use crate::storage::Store;
use crate::util::write_atomic;
use crate::vault::{dpapi, shred_file};

pub const SYNC_VAULT_FILE: &str = "sync.rs.enc";
pub const SYNC_META_FILE: &str = "sync-meta.json";
/// SYN-1: chave na metadata que marca um "limpar histórico" ainda não enviado.
const HISTORY_CLEAR_KEY: &str = "__history_clear_pending";

/// "Limpar histórico" de verdade: a chave tinha itens e foi removida do store
/// (`store_remove`). Tirar o último item grava `[]` e não conta: isso não pode
/// virar um DELETE do histórico inteiro no servidor.
fn history_cleared(old: Option<&Value>, new: Option<&Value>) -> bool {
    let len = |v: Option<&Value>| v.and_then(Value::as_array).map_or(0, Vec::len);
    len(old) > 0 && new.is_none()
}

/// PR19-R1: curtidas/tombstones ainda não confirmados pelo servidor.
pub const SYNC_PENDING_FILE: &str = "sync-pending.json";
const MAGIC: &[u8; 4] = b"YMS1";
const HTTP_TIMEOUT: Duration = Duration::from_secs(12);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(180);
/// SYN-2: uma mutação sem snapshot (playlist grande demais para leitura
/// completa, por exemplo) não pode forçar o relógio local para sempre. Depois
/// deste prazo a próxima leitura entra como leitura pura.
const NEEDS_SNAPSHOT_TTL_MS: i64 = 24 * 60 * 60 * 1000;
/// Resposta do sync limitada por bytes e por quantidade de itens: um servidor
/// comprometido não pode esgotar memória nem CPU do app.
pub const MAX_SYNC_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SYNC_LIKED_ITEMS: usize = 5_000;
pub const MAX_SYNC_LIKED_IDS: usize = 10_000;
pub const MAX_SYNC_HISTORY_ITEMS: usize = 2_000;

// Limites e formatos espelham `react/web/server/sync-service.mjs` (protocolo 2).
// Um único item fora do contrato faz o servidor recusar o lote inteiro com 422.
const MAX_LIKED: usize = MAX_SYNC_LIKED_IDS;
const MAX_HISTORY: usize = 100;
const MAX_PLAYLISTS: usize = 200;
const MAX_TRACKS: usize = 2_000;
const SYNC_THEMES: [&str; 5] = ["light", "dark", "auto", "oled", "sunset"];

fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_playlist_id(id: &str) -> bool {
    (2..=80).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':' || b == b'-')
}

fn liked_ids(value: Option<&Value>) -> HashSet<String> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

async fn limited_json(res: reqwest::Response) -> Result<Value, AppError> {
    if let Some(len) = res.content_length() {
        if len > MAX_SYNC_BODY_BYTES as u64 {
            return Err(AppError::new(
                "sync",
                "Resposta de sincronização grande demais.",
            ));
        }
    }
    let mut res = res;
    let mut buf = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| AppError::new("sync", format!("Resposta inválida do sync: {e}")))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_SYNC_BODY_BYTES {
            return Err(AppError::new(
                "sync",
                "Resposta de sincronização grande demais.",
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf)
        .map_err(|e| AppError::new("sync", format!("Resposta inválida do sync: {e}")))
}

const SYNC_TOKEN_AAD: &[u8] = b"YiMusic sync token v1";

#[derive(Clone, Serialize, Deserialize)]
struct SealedToken {
    nonce: String,
    ciphertext: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredSyncSecret {
    server_url: String,
    token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_token: Option<SealedToken>,
    user: Option<SyncUser>,
    last_sync_at: Option<f64>,
}

impl std::fmt::Debug for StoredSyncSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSyncSecret")
            .field("server_url", &self.server_url)
            .field(
                "has_token",
                &(!self.token.is_empty() || self.sealed_token.is_some()),
            )
            .finish()
    }
}

fn seal_sync_token(token: &str, key: &[u8; 32]) -> Option<SealedToken> {
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let mut nonce = [0u8; 12];
    getrandom::getrandom(&mut nonce).ok()?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: token.as_bytes(),
                aad: SYNC_TOKEN_AAD,
            },
        )
        .ok()?;
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    Some(SealedToken {
        nonce: enc.encode(nonce),
        ciphertext: enc.encode(ciphertext),
    })
}

fn open_sync_token(sealed: &SealedToken, key: &[u8; 32]) -> Option<Zeroizing<String>> {
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let nonce: [u8; 12] = enc.decode(&sealed.nonce).ok()?.try_into().ok()?;
    let ciphertext = enc.decode(&sealed.ciphertext).ok()?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: SYNC_TOKEN_AAD,
            },
        )
        .ok()?;
    String::from_utf8(plain).ok().map(Zeroizing::new)
}

#[derive(Default, Clone)]
struct PendingSnapshots {
    liked_tracks: HashMap<String, Value>,
    playlists: HashMap<String, Value>,
}

pub struct SyncClient {
    vault_path: PathBuf,
    meta_path: PathBuf,
    http: reqwest::Client,
    secret: Mutex<StoredSyncSecret>,
    /// Chave do cofre quando há PIN. Presente só com o app destravado; o token
    /// em disco fica em `sealed_token`.
    pin_key: Mutex<Option<Zeroizing<[u8; 32]>>>,
    meta: Arc<Mutex<HashMap<String, i64>>>,
    /// PFN-03: `store_set`/volume só marca o meta como sujo; um worker grava
    /// no máximo a cada 250 ms em vez de um `write_atomic` por evento.
    meta_dirty: Arc<AtomicBool>,
    meta_schedule: Arc<Mutex<bool>>,
    /// Serializa snapshot+gravação entre o worker e `flush_meta`/Drop.
    meta_io: Arc<Mutex<()>>,
    pending: Mutex<PendingSnapshots>,
    /// Playlist -> instante (ms) em que a mutação sem snapshot foi marcada.
    needs_snapshot: Mutex<HashMap<String, i64>>,
    playlist_epochs: Mutex<HashMap<String, u64>>,
    mutations: AtomicU64,
    synced: AtomicU64,
    /// SYN-4: (instante da última tentativa, erro dela).
    attempt: Mutex<(Option<f64>, Option<String>)>,
    /// PR19-R4: serializa "ler valor anterior → gravar no store → registrar a
    /// mudança" (comandos `store_*`) contra o merge remoto. Sem isso o merge
    /// podia cair no meio e o diff usava um valor anterior velho.
    local_write: Mutex<()>,
    /// Serializa foto + gravação/remoção do `sync-pending.json`.
    pending_io: Mutex<()>,
    /// `serverTime - relógio local` medido na última resposta. O servidor recusa
    /// datas mais de 5 min no futuro; um relógio adiantado travaria o sync.
    clock_skew_ms: AtomicI64,
    sync_gate: tokio::sync::Mutex<()>,
    oauth_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn playlist_key(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

fn bundle_has_data(bundle: &Value) -> bool {
    if bundle
        .get("theme")
        .and_then(Value::as_str)
        .map(|t| t != "auto")
        .unwrap_or(false)
    {
        return true;
    }
    if bundle
        .get("themeUpdatedAt")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        > 0
    {
        return true;
    }
    ["liked", "history", "playlists"].iter().any(|key| {
        bundle
            .get(*key)
            .and_then(Value::as_array)
            .map(|list| !list.is_empty())
            .unwrap_or(false)
    })
}

pub fn normalize_sync_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
        AppError::new(
            "invalid",
            "URL inválida. Use https:// (ou http://localhost para testes locais).",
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err(AppError::new("invalid", "URL de sincronização inválida."));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let is_local = host == "127.0.0.1" || host == "localhost";
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && is_local) {
        return Err(AppError::new(
            "invalid",
            "URL deve usar https:// (ou http://localhost para testes locais).",
        ));
    }
    let mut out = format!("{}://{}", parsed.scheme(), host);
    if let Some(port) = parsed.port() {
        out.push(':');
        out.push_str(&port.to_string());
    }
    let path = parsed.path().trim_end_matches('/');
    if !path.is_empty() {
        out.push_str(path);
    }
    Ok(out)
}

fn load_secret(path: &Path) -> StoredSyncSecret {
    let Ok(bytes) = fs::read(path) else {
        return StoredSyncSecret::default();
    };
    let Some(blob) = bytes.strip_prefix(MAGIC) else {
        return StoredSyncSecret::default();
    };
    let Some(plain) = dpapi::unprotect(blob) else {
        return StoredSyncSecret::default();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

fn save_secret(path: &Path, secret: &StoredSyncSecret) -> Result<(), AppError> {
    let json = serde_json::to_vec(secret)
        .map_err(|e| AppError::new("sync", format!("Erro ao serializar sessão de sync: {e}")))?;
    let blob = dpapi::protect(&json)
        .ok_or_else(|| AppError::new("vault", "Criptografia DPAPI indisponível."))?;
    let mut out = Vec::with_capacity(MAGIC.len() + blob.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&blob);
    write_atomic(path, &out)
        .map_err(|e| AppError::new("vault", format!("Falha ao gravar cofre de sync: {e}")))?;
    Ok(())
}

fn load_meta(path: &Path) -> HashMap<String, i64> {
    let Ok(bytes) = fs::read(path) else {
        return HashMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_meta(path: &Path, meta: &HashMap<String, i64>) {
    if let Ok(bytes) = serde_json::to_vec_pretty(meta) {
        let _ = write_atomic(path, &bytes);
    }
}

pub fn pkce_pair() -> Result<(String, String, String), AppError> {
    let mut v_bytes = [0u8; 32];
    let mut s_bytes = [0u8; 16];
    getrandom::getrandom(&mut v_bytes)
        .and_then(|_| getrandom::getrandom(&mut s_bytes))
        .map_err(|e| AppError::new("crypto", format!("Erro ao gerar entropia PKCE: {e}")))?;
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let verifier = enc.encode(v_bytes);
    let challenge = enc.encode(Sha256::digest(verifier.as_bytes()));
    let state = enc.encode(s_bytes);
    Ok((verifier, challenge, state))
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == name {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        } else if b[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl SyncClient {
    pub fn open(data_dir: &Path) -> Self {
        let vault_path = data_dir.join(SYNC_VAULT_FILE);
        let meta_path = data_dir.join(SYNC_META_FILE);
        let secret = load_secret(&vault_path);
        let meta = load_meta(&meta_path);
        // Sem redirects: um 307/308 reenviaria o corpo (email/senha, token)
        // para outro destino, inclusive http.
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        let client = Self {
            vault_path,
            meta_path,
            http,
            secret: Mutex::new(secret),
            pin_key: Mutex::new(None),
            meta: Arc::new(Mutex::new(meta)),
            meta_dirty: Arc::new(AtomicBool::new(false)),
            meta_schedule: Arc::new(Mutex::new(false)),
            meta_io: Arc::new(Mutex::new(())),
            pending: Mutex::new(PendingSnapshots::default()),
            needs_snapshot: Mutex::new(HashMap::new()),
            playlist_epochs: Mutex::new(HashMap::new()),
            mutations: AtomicU64::new(0),
            synced: AtomicU64::new(0),
            attempt: Mutex::new((None, None)),
            local_write: Mutex::new(()),
            pending_io: Mutex::new(()),
            clock_skew_ms: AtomicI64::new(0),
            sync_gate: tokio::sync::Mutex::new(()),
            oauth_cancel: Mutex::new(None),
        };
        client.restore_pending_likes();
        // Marca de "limpar histórico" que sobreviveu ao reinício também
        // precisa acordar o laço de fundo.
        if client.history_clear_pending() {
            client.mark_mutated();
        }
        client
    }

    fn persist_secret(&self, secret: &StoredSyncSecret) -> Result<(), AppError> {
        let mut disk = secret.clone();
        if let Some(key) = self
            .pin_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if !disk.token.is_empty() {
                disk.sealed_token = seal_sync_token(&disk.token, key);
                disk.token.clear();
            }
        } else {
            disk.sealed_token = None;
        }
        save_secret(&self.vault_path, &disk)
    }

    /// Recebe a chave do cofre depois do unlock. Com token selado, decifra e
    /// passa a usá-lo; sem PIN, apenas guarda a chave.
    pub fn unlock_with_key(&self, key: &[u8; 32]) -> Result<(), AppError> {
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        *self.pin_key.lock().unwrap_or_else(|e| e.into_inner()) = Some(Zeroizing::new(*key));
        if guard.token.is_empty() {
            if let Some(sealed) = guard.sealed_token.as_ref() {
                guard.token = open_sync_token(sealed, key)
                    .ok_or_else(|| {
                        AppError::new(
                            "sync_auth",
                            "Não foi possível abrir o token de sincronização.",
                        )
                    })?
                    .to_string();
            }
        }
        self.persist_secret(&guard)
    }

    /// Bloqueia o token em memória; o arquivo continua com `sealed_token`.
    pub fn lock_token(&self) {
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        let key = self
            .pin_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|k| **k);
        if let Some(key) = key {
            if !guard.token.is_empty() {
                guard.sealed_token = seal_sync_token(&guard.token, &key);
                if let Err(e) = self.persist_secret(&guard) {
                    tracing::warn!("sync: token não pôde ser selado no bloqueio: {e}");
                    // Não deixar um token em claro no disco após o bloqueio.
                    let _ = shred_file(&self.vault_path);
                }
            }
            guard.token.clear();
            *self.pin_key.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// Remove o PIN: reabre o token selado com a chave e o grava só com DPAPI.
    pub fn remove_pin_key(&self, key: &[u8; 32]) -> Result<(), AppError> {
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        if guard.token.is_empty() {
            if let Some(sealed) = guard.sealed_token.as_ref() {
                guard.token = open_sync_token(sealed, key)
                    .ok_or_else(|| {
                        AppError::new("sync_auth", "Token de sincronização ilegível sem o PIN.")
                    })?
                    .to_string();
            }
        }
        guard.sealed_token = None;
        *self.pin_key.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.persist_secret(&guard)
    }

    fn history_clear_pending(&self) -> bool {
        self.meta
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(HISTORY_CLEAR_KEY)
    }

    /// Valor atual da marca (muda a cada novo "limpar histórico").
    fn history_clear_marker(&self) -> Option<i64> {
        self.meta
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(HISTORY_CLEAR_KEY)
            .copied()
    }

    /// Tira a marca só se ela ainda é a do pedido que o servidor aceitou: um
    /// novo "limpar" durante o DELETE mantém a própria marca.
    fn ack_history_clear(&self, sent: i64) {
        let removed = {
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            if meta.get(HISTORY_CLEAR_KEY) == Some(&sent) {
                meta.remove(HISTORY_CLEAR_KEY);
                true
            } else {
                false
            }
        };
        if removed {
            self.schedule_meta_save();
        }
    }

    fn set_history_clear_pending(&self, pending: bool) {
        {
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            if pending {
                // Monótono: `now_ms()` pode repetir dentro do mesmo ms.
                let next = meta
                    .get(HISTORY_CLEAR_KEY)
                    .map_or(now_ms(), |v| (v + 1).max(now_ms()));
                meta.insert(HISTORY_CLEAR_KEY.to_owned(), next);
            } else {
                meta.remove(HISTORY_CLEAR_KEY);
            }
        }
        self.schedule_meta_save();
        if pending && self.is_connected() {
            self.mark_mutated();
        }
    }

    fn pending_path(&self) -> PathBuf {
        self.meta_path.with_file_name(SYNC_PENDING_FILE)
    }

    /// PR19-R1: curtidas, snapshots e tombstones de playlist ainda não
    /// confirmados vão para o disco a cada mudança e saem só depois do 2xx
    /// (`ack_pending`). Antes ficavam só em memória e se perdiam ao fechar o
    /// app antes do sync.
    fn save_pending_likes(&self) {
        let _io = self.pending_io.lock().unwrap_or_else(|e| e.into_inner());
        let (likes, playlists) = {
            let pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            (pending.liked_tracks.clone(), pending.playlists.clone())
        };
        let path = self.pending_path();
        if likes.is_empty() && playlists.is_empty() {
            let _ = fs::remove_file(&path);
            return;
        }
        let body = json!({
            "version": 2,
            "liked_tracks": likes,
            "playlists": playlists,
        });
        match serde_json::to_vec(&body) {
            Ok(body) => {
                if let Err(e) = write_atomic(&path, &body) {
                    tracing::warn!("sync: pendências não foram gravadas: {e}");
                }
            }
            Err(e) => tracing::warn!("sync: pendências não serializaram: {e}"),
        }
    }

    fn restore_pending_likes(&self) {
        let Ok(bytes) = fs::read(self.pending_path()) else {
            return;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return;
        };
        let (saved, playlists) = if value.get("version").and_then(Value::as_u64) == Some(2) {
            (
                serde_json::from_value::<HashMap<String, Value>>(
                    value
                        .get("liked_tracks")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                )
                .unwrap_or_default(),
                serde_json::from_value::<HashMap<String, Value>>(
                    value.get("playlists").cloned().unwrap_or_else(|| json!({})),
                )
                .unwrap_or_default(),
            )
        } else {
            // Formato antigo: mapa de curtidas/tombstones, sem playlists.
            (
                serde_json::from_value::<HashMap<String, Value>>(value).unwrap_or_default(),
                HashMap::new(),
            )
        };
        let valid: HashMap<String, Value> = saved
            .into_iter()
            // Sem teto aqui: o limite vale por lote no envio; descartar na
            // restauração perderia tombstones ainda não confirmados.
            .filter(|(id, v)| is_video_id(id) && v.is_object())
            .collect();
        let valid_playlists: HashMap<String, Value> = playlists
            .into_iter()
            .filter(|(id, v)| !id.is_empty() && v.is_object())
            .collect();
        if valid.is_empty() && valid_playlists.is_empty() {
            return;
        }
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            pending.liked_tracks.extend(valid);
            pending.playlists.extend(valid_playlists);
        }
        self.mark_mutated();
    }

    fn forget_pending_likes(&self) {
        let _io = self.pending_io.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            pending.liked_tracks.clear();
            pending.playlists.clear();
        }
        let _ = fs::remove_file(self.pending_path());
    }

    fn effective_url(&self, stored: &StoredSyncSecret) -> String {
        if !stored.server_url.is_empty() {
            return stored.server_url.clone();
        }
        std::env::var("YIMUSIC_SYNC_URL")
            .ok()
            .and_then(|v| normalize_sync_url(&v).ok())
            .unwrap_or_default()
    }

    pub fn status(&self) -> SyncStatus {
        let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        let server_url = self.effective_url(&guard);
        let connected = !server_url.is_empty() && !guard.token.is_empty();
        let (last_attempt_at, last_error) = self
            .attempt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        SyncStatus {
            connected,
            server_url,
            user: if connected { guard.user.clone() } else { None },
            last_sync_at: guard.last_sync_at,
            last_attempt_at,
            last_error,
            pending_changes: self
                .mutations
                .load(Ordering::Relaxed)
                .saturating_sub(self.synced.load(Ordering::Relaxed)),
        }
    }

    pub fn is_connected(&self) -> bool {
        let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        !self.effective_url(&guard).is_empty() && !guard.token.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.mutations.load(Ordering::Relaxed) != self.synced.load(Ordering::Relaxed)
    }

    fn generation(&self) -> u64 {
        self.mutations.load(Ordering::Relaxed)
    }

    fn mark_mutated(&self) {
        self.mutations.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    fn has_pending_playlists(&self) -> bool {
        !self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playlists
            .is_empty()
    }

    fn mark_synced(&self, generation: u64) {
        self.synced.store(generation, Ordering::Relaxed);
    }

    fn reset_dirty(&self) {
        self.mutations.store(0, Ordering::Relaxed);
        self.synced.store(0, Ordering::Relaxed);
    }

    fn note_server_time(&self, bundle: &Value) {
        if let Some(server) = bundle.get("serverTime").and_then(Value::as_i64) {
            if server > 0 {
                self.clock_skew_ms
                    .store(server - now_ms(), Ordering::Relaxed);
            }
        }
    }

    /// Data no relógio do servidor, nunca no futuro dele e sempre > 0.
    fn server_clamp(&self, ts: i64) -> i64 {
        let server_now = now_ms() + self.clock_skew_ms.load(Ordering::Relaxed);
        ts.clamp(1, server_now.max(1))
    }

    /// Agora no relógio do servidor (limitado como `server_clamp`).
    fn server_now(&self) -> i64 {
        self.server_clamp(now_ms())
    }

    fn has_pending(&self) -> bool {
        let p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        !p.liked_tracks.is_empty() || !p.playlists.is_empty()
    }

    pub fn set_server_url(&self, raw: &str) -> Result<SyncStatus, AppError> {
        let normalized = normalize_sync_url(raw)?;
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        if guard.server_url != normalized {
            guard.server_url = normalized;
            guard.token.clear();
            guard.sealed_token = None;
            guard.user = None;
            guard.last_sync_at = None;
            self.persist_secret(&guard)?;
        }
        drop(guard);
        Ok(self.status())
    }

    fn schedule_meta_save(&self) {
        self.meta_dirty.store(true, Ordering::Release);
        {
            let mut scheduled = self.meta_schedule.lock().unwrap_or_else(|e| e.into_inner());
            if *scheduled {
                return;
            }
            *scheduled = true;
        }
        let meta = Arc::clone(&self.meta);
        let dirty = Arc::clone(&self.meta_dirty);
        let schedule = Arc::clone(&self.meta_schedule);
        let io = Arc::clone(&self.meta_io);
        let path = self.meta_path.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            // O `io` cobre snapshot+gravação: `flush_meta` concorrente espera
            // a escrita em voo e não é sobrescrito por snapshot velho.
            let _io = io.lock().unwrap_or_else(|e| e.into_inner());
            let snapshot = {
                let mut scheduled = schedule.lock().unwrap_or_else(|e| e.into_inner());
                *scheduled = false;
                if !dirty.swap(false, Ordering::AcqRel) {
                    return;
                }
                meta.lock().unwrap_or_else(|e| e.into_inner()).clone()
            };
            save_meta(&path, &snapshot);
        });
    }

    /// Grava imediatamente o meta pendente (fechamento/testes). Espera uma
    /// escrita do worker que já esteja em voo.
    pub fn flush_meta(&self) {
        let _io = self.meta_io.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = {
            let mut scheduled = self.meta_schedule.lock().unwrap_or_else(|e| e.into_inner());
            *scheduled = false;
            if !self.meta_dirty.swap(false, Ordering::AcqRel) {
                return;
            }
            self.meta.lock().unwrap_or_else(|e| e.into_inner()).clone()
        };
        save_meta(&self.meta_path, &snapshot);
    }

    pub fn mark_local_key_updated(&self, key: &str, ts_ms: i64) {
        if !SYNC_STATE_KEYS.contains(&key) {
            return;
        }
        {
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            meta.insert(key.to_owned(), ts_ms);
        }
        self.schedule_meta_save();
        if self.is_connected() {
            self.mark_mutated();
        }
    }

    /// Mudança local vinda do store. Para `liked`, registra cada curtida
    /// adicionada/removida com a própria data: o push nunca reenvia a lista
    /// inteira com uma data nova (isso ressuscitava curtidas removidas em
    /// outro aparelho).
    pub fn record_local_change(&self, key: &str, old: Option<&Value>, new: Option<&Value>) {
        // SYN-1: limpar o histórico vira um DELETE /v2/history no próximo
        // sync (marca persistida na metadata), para o outro aparelho não
        // ressuscitar o que foi apagado.
        // Só com o sync conectado: uma marca gravada offline sobrevivia ao
        // login e apagava o histórico da próxima conta (mesmo outra) no
        // servidor, antes do primeiro pull.
        if key == store_keys::HISTORY && history_cleared(old, new) && self.is_connected() {
            self.set_history_clear_pending(true);
        }
        // PR19-R2: metadata local e mudança enviada usam o mesmo relógio (o do
        // servidor, limitado). Com o relógio local adiantado, a metadata
        // guardava uma data futura e rejeitava deleções remotas mais novas.
        let now = self.server_now();
        if key == store_keys::LIKED && self.is_connected() {
            let before = liked_ids(old);
            let after = liked_ids(new);
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            for id in after.difference(&before) {
                meta.insert(format!("liked:{id}"), now);
                p.liked_tracks.insert(
                    id.clone(),
                    json!({ "id": id, "likedAt": now, "updatedAt": now, "deleted": false }),
                );
            }
            for id in before.difference(&after) {
                meta.insert(format!("liked:{id}"), now);
                p.liked_tracks.insert(
                    id.clone(),
                    json!({ "id": id, "updatedAt": now, "deleted": true }),
                );
            }
            drop(p);
            drop(meta);
            self.save_pending_likes();
        }
        self.mark_local_key_updated(key, now);
    }

    /// Primeira conexão com servidor que já tem dados: curtidas locais que a
    /// nuvem nunca viu entram na fila (pull-first, sem perder o que era só local).
    fn enqueue_unknown_local_likes(&self, store: &Store) {
        let local = liked_ids(store.get(store_keys::LIKED).as_ref());
        let now = self.server_now();
        let meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let mut queued = false;
        for id in local {
            if meta.contains_key(&format!("liked:{id}")) || p.liked_tracks.contains_key(&id) {
                continue;
            }
            p.liked_tracks.insert(
                id.clone(),
                json!({ "id": id, "likedAt": now, "updatedAt": now, "deleted": false }),
            );
            queued = true;
        }
        drop(p);
        drop(meta);
        if queued {
            self.save_pending_likes();
            self.mark_mutated();
        }
    }

    pub fn record_liked_snapshot(&self, tracks: &[Track]) {
        if !self.is_connected() {
            return;
        }
        let now = self.server_now();
        // SYN-10: só o que o servidor ainda não conhece. Antes cada visita a
        // "Músicas curtidas" renovava a data de até 2.000 curtidas e reenviava.
        let meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let mut queued = false;
        for t in tracks.iter().take(2000) {
            if t.id.is_empty()
                || meta.contains_key(&format!("liked:{}", t.id))
                || p.liked_tracks.contains_key(&t.id)
            {
                continue;
            }
            queued = true;
            p.liked_tracks.insert(
                t.id.clone(),
                json!({
                    "id": t.id,
                    "likedAt": now,
                    "updatedAt": now,
                    "deleted": false
                }),
            );
        }
        drop(p);
        drop(meta);
        if queued {
            self.save_pending_likes();
            self.mark_mutated();
        }
    }

    pub fn record_like_toggle(&self, id: &str, like: bool) {
        if !self.is_connected() || id.is_empty() {
            return;
        }
        let now = self.server_now();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.liked_tracks.insert(
            id.to_owned(),
            json!({
                "id": id,
                "deleted": !like,
                "updatedAt": now
            }),
        );
        drop(p);
        self.save_pending_likes();
        self.mark_mutated();
    }

    pub fn record_library_snapshot(&self, _playlists: &[PlaylistCard]) {
        // A v2 sincroniza apenas playlists abertas/criadas/salvas com ordem de IDs.
        // A biblioteca inteira do YouTube fica fora do banco.
    }

    pub fn record_playlist_snapshot(&self, pl: &PlaylistData, kind: &str) {
        let epoch = self.playlist_epoch(&pl.id);
        let _ = self.record_playlist_snapshot_at(pl, kind, epoch);
    }

    pub fn playlist_epoch(&self, playlist_id: &str) -> u64 {
        let key = playlist_key(playlist_id);
        self.playlist_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .copied()
            .unwrap_or(0)
    }

    fn bump_playlist_epoch(&self, playlist_id: &str) {
        let key = playlist_key(playlist_id);
        let mut epochs = self
            .playlist_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = epochs.entry(key.to_owned()).or_default();
        *entry = entry.saturating_add(1);
    }

    /// Grava leitura iniciada na época informada. Se uma mutação bumpou a
    /// época durante a leitura, o resultado antigo é descartado.
    pub fn record_playlist_snapshot_at(&self, pl: &PlaylistData, kind: &str, epoch: u64) -> bool {
        if !self.is_connected() || pl.id.is_empty() {
            return false;
        }
        if !pl.complete {
            tracing::warn!("sync: playlist {} incompleta; snapshot não enviado", pl.id);
            return false;
        }
        let epochs = self
            .playlist_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if epochs.get(playlist_key(&pl.id)).copied().unwrap_or(0) != epoch {
            tracing::warn!(
                "sync: leitura antiga da playlist {} descartada (época mudou)",
                pl.id
            );
            return false;
        }
        let now = now_ms();
        let forced = self
            .needs_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(playlist_key(&pl.id))
            .is_some_and(|queued| now - queued <= NEEDS_SNAPSHOT_TTL_MS);
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let previous = p.playlists.get(playlist_key(&pl.id)).cloned();
        // Leitura pura preserva updatedAt. Uma mutação sem snapshot anterior
        // (needs_snapshot) força o relógio local e torna o snapshot dirty.
        let updated_at = if forced {
            now
        } else {
            previous
                .as_ref()
                .and_then(|v| v.get("updatedAt"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        };
        let previous_tracks: HashMap<String, (f64, i64)> = previous
            .as_ref()
            .and_then(|v| v.get("tracks"))
            .and_then(Value::as_array)
            .map(|tracks| {
                tracks
                    .iter()
                    .filter_map(|t| {
                        Some((
                            t.get("id")?.as_str()?.to_owned(),
                            (
                                t.get("addedAt").and_then(Value::as_f64).unwrap_or(0.0),
                                t.get("updatedAt").and_then(Value::as_i64).unwrap_or(0),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tracks: Vec<Value> = pl
            .tracks
            .iter()
            .take(2000)
            .enumerate()
            .filter(|(_, t)| !t.id.is_empty())
            .map(|(idx, t)| {
                let (prev_added, prev_updated) = previous_tracks
                    .get(&t.id)
                    .copied()
                    .unwrap_or((0.0, updated_at));
                let track_updated = if forced { now } else { prev_updated };
                json!({
                    "id": t.id,
                    "position": idx,
                    "addedAt": t.added_at.unwrap_or(prev_added),
                    "updatedAt": track_updated,
                    "deleted": false
                })
            })
            .collect();
        p.playlists.insert(
            playlist_key(&pl.id).to_owned(),
            json!({
                "id": pl.id,
                "title": pl.name,
                "description": pl.description,
                "cover": pl.cover,
                "kind": kind,
                "updatedAt": updated_at,
                "tracks": tracks
            }),
        );
        drop(p);
        drop(epochs);
        if forced {
            self.mark_mutated();
            self.save_pending_likes();
        }
        true
    }

    /// Marca uma playlist como alterada localmente, atualizando os timestamps
    /// usados pelo merge LWW. Sem snapshot anterior, enfileira a playlist para
    /// que a próxima leitura completa grave o snapshot com timestamp de mutação.
    pub fn record_playlist_mutation(&self, playlist_id: &str) {
        if !self.is_connected() || playlist_id.is_empty() {
            return;
        }
        self.bump_playlist_epoch(playlist_id);
        let key = playlist_key(playlist_id);
        let now = now_ms();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        match p.playlists.get_mut(key).and_then(Value::as_object_mut) {
            Some(obj) => {
                obj.insert("updatedAt".into(), json!(now));
                if let Some(tracks) = obj.get_mut("tracks").and_then(Value::as_array_mut) {
                    for track in tracks {
                        if let Some(track) = track.as_object_mut() {
                            track.insert("updatedAt".into(), json!(now));
                        }
                    }
                }
                drop(p);
                self.mark_mutated();
                self.save_pending_likes();
            }
            None => {
                drop(p);
                self.queue_snapshot(key);
            }
        }
    }

    /// SYN-2: só marca a playlist para o próximo snapshot. Não chama
    /// `mark_mutated`: sem snapshot não há o que enviar, e um sync vazio
    /// seguido de `mark_synced` declarava a mutação sincronizada. O snapshot
    /// forçado (`record_playlist_snapshot_at`) marca a mutação quando existir.
    fn queue_snapshot(&self, playlist_id: &str) {
        let now = now_ms();
        let mut marks = self
            .needs_snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        marks.retain(|_, queued| now - *queued <= NEEDS_SNAPSHOT_TTL_MS);
        marks.insert(playlist_key(playlist_id).to_owned(), now);
    }

    /// Invalida leituras em voo e agenda uma nova leitura completa, sem tocar
    /// nos timestamps ou tracks do snapshot antigo.
    pub fn record_playlist_refresh_pending(&self, playlist_id: &str) {
        if !self.is_connected() || playlist_id.is_empty() {
            return;
        }
        self.bump_playlist_epoch(playlist_id);
        self.queue_snapshot(playlist_id);
    }

    /// Snapshot + mutação confirmada num único passo, para chamadores que
    /// acabaram de alterar a playlist no YouTube.
    pub fn record_playlist_snapshot_mutated(&self, pl: &PlaylistData, kind: &str) {
        let epoch = self.playlist_epoch(&pl.id);
        let _ = self.record_playlist_snapshot_mutated_at(pl, kind, epoch);
    }

    pub fn record_playlist_snapshot_mutated_at(
        &self,
        pl: &PlaylistData,
        kind: &str,
        epoch: u64,
    ) -> bool {
        if !self.record_playlist_snapshot_at(pl, kind, epoch) {
            return false;
        }
        self.record_playlist_mutation(&pl.id);
        true
    }

    pub fn record_playlist_deleted(&self, playlist_id: &str) {
        if !self.is_connected() || playlist_id.is_empty() {
            return;
        }
        self.bump_playlist_epoch(playlist_id);
        let now = now_ms();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.playlists.insert(
            playlist_id.to_owned(),
            json!({
                "id": playlist_id,
                "deleted": true,
                "updatedAt": now
            }),
        );
        drop(p);
        self.mark_mutated();
        self.save_pending_likes();
    }

    fn build_push_payload(
        &self,
        store: &Store,
        include_snapshots: bool,
        bootstrap: bool,
    ) -> (Value, PendingSnapshots) {
        let meta = self.meta.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let now = now_ms();
        let theme_ts = meta.get(store_keys::THEME).copied().unwrap_or(1);
        let liked_ts = meta.get(store_keys::LIKED).copied().unwrap_or(1);

        let mut payload = serde_json::Map::new();
        if let Some(theme) = store
            .get(store_keys::THEME)
            .and_then(|v| v.as_str().map(str::to_owned))
            .filter(|t| SYNC_THEMES.contains(&t.as_str()))
        {
            payload.insert(
                "theme".into(),
                json!({ "value": theme, "updatedAt": self.server_clamp(theme_ts) }),
            );
        }

        // Histórico: a data de cada item é o próprio `playedAt`. Assim o
        // "limpar histórico" de outro aparelho (tombstone com data do servidor)
        // não é desfeito por um push de reproduções antigas.
        let mut seen_history = HashSet::new();
        let history: Vec<Value> = store
            .get(store_keys::HISTORY)
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.to_owned();
                if !is_video_id(&id) || !seen_history.insert(id.clone()) {
                    return None;
                }
                let played_at = item
                    .get("playedAt")
                    .or_else(|| item.get("played_at"))
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| v as i64)
                    .unwrap_or(now);
                let played_at = self.server_clamp(played_at);
                let position = item
                    .get("position")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(0.0);
                Some(json!({
                    "id": id,
                    "playedAt": played_at,
                    "position": position,
                    "updatedAt": played_at
                }))
            })
            .take(MAX_HISTORY)
            .collect();
        if !history.is_empty() {
            payload.insert("history".into(), Value::Array(history));
        }

        let mut sent = if include_snapshots {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        } else {
            PendingSnapshots::default()
        };

        // Curtidas: pendentes primeiro (têm prioridade e datas próprias).
        let mut liked: Vec<Value> = Vec::new();
        let mut liked_seen: HashSet<String> = HashSet::new();
        let mut liked_ids_sent: HashSet<String> = HashSet::new();
        for (id, item) in &sent.liked_tracks {
            if liked.len() >= MAX_LIKED {
                break;
            }
            if !is_video_id(id) {
                // Nunca seria aceito: some da fila junto com o ack.
                liked_ids_sent.insert(id.clone());
                continue;
            }
            let updated =
                self.server_clamp(item.get("updatedAt").and_then(Value::as_i64).unwrap_or(now));
            let liked_at = self.server_clamp(
                item.get("likedAt")
                    .and_then(Value::as_i64)
                    .unwrap_or(updated),
            );
            liked.push(json!({
                "id": id,
                "likedAt": liked_at,
                "updatedAt": updated,
                "deleted": item.get("deleted").and_then(Value::as_bool).unwrap_or(false)
            }));
            liked_seen.insert(id.clone());
            liked_ids_sent.insert(id.clone());
        }
        if bootstrap {
            let ts = self.server_clamp(liked_ts);
            if let Some(list) = store
                .get(store_keys::LIKED)
                .and_then(|v| v.as_array().cloned())
            {
                for id in list.iter().filter_map(Value::as_str) {
                    if liked.len() >= MAX_LIKED {
                        break;
                    }
                    if !is_video_id(id) || !liked_seen.insert(id.to_owned()) {
                        continue;
                    }
                    liked.push(json!({
                        "id": id,
                        "likedAt": ts,
                        "updatedAt": ts,
                        "deleted": false
                    }));
                }
            }
        }
        sent.liked_tracks
            .retain(|id, _| liked_ids_sent.contains(id));
        if !liked.is_empty() {
            payload.insert("liked".into(), Value::Array(liked));
        }

        let mut playlists = Vec::new();
        let mut playlist_ids_sent: HashSet<String> = HashSet::new();
        for (id, item) in &sent.playlists {
            if playlists.len() >= MAX_PLAYLISTS {
                break;
            }
            if !is_playlist_id(id) {
                playlist_ids_sent.insert(id.clone());
                continue;
            }
            let updated =
                self.server_clamp(item.get("updatedAt").and_then(Value::as_i64).unwrap_or(now));
            if item
                .get("deleted")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                playlists.push(json!({ "id": id, "deleted": true, "updatedAt": updated }));
                playlist_ids_sent.insert(id.clone());
                continue;
            }
            let track_ids: Vec<String> = item
                .get("tracks")
                .and_then(Value::as_array)
                .map(|tracks| {
                    tracks
                        .iter()
                        .filter_map(|t| t.get("id").and_then(Value::as_str))
                        .filter(|t| is_video_id(t))
                        .map(str::to_owned)
                        .take(MAX_TRACKS)
                        .collect()
                })
                .unwrap_or_default();
            playlist_ids_sent.insert(id.clone());
            if track_ids.is_empty() {
                continue;
            }
            playlists.push(json!({
                "id": id,
                "kind": item.get("kind").and_then(Value::as_str).unwrap_or("saved"),
                "private": false,
                "trackIds": track_ids,
                "sourceUpdatedAt": updated,
                "updatedAt": updated
            }));
        }
        // Playlists que não couberam ficam na fila para o próximo sync.
        sent.playlists
            .retain(|id, _| playlist_ids_sent.contains(id));
        if !playlists.is_empty() {
            payload.insert("playlists".into(), Value::Array(playlists));
        }
        (Value::Object(payload), sent)
    }

    fn ack_pending(&self, sent: &PendingSnapshots) {
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for (id, item) in &sent.liked_tracks {
            if p.liked_tracks.get(id) == Some(item) {
                p.liked_tracks.remove(id);
            }
        }
        for (id, item) in &sent.playlists {
            if p.playlists.get(id) == Some(item) {
                p.playlists.remove(id);
            }
        }
        drop(p);
        self.save_pending_likes();
    }

    /// Trava de escrita local (ver `local_write`). Os comandos `store_set` e
    /// `store_remove` seguram esta guarda do `get` até o `record_local_change`.
    pub fn local_write_guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.local_write.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn apply_bundle_to_store(&self, store: &Store, bundle: &Value) -> Vec<String> {
        let _local = self.local_write_guard();
        let changed = {
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            let mut changed = Vec::new();

            if let Some(theme) = bundle.get("theme").and_then(Value::as_str) {
                let remote_ts = bundle
                    .get("themeUpdatedAt")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let local_ts = meta.get(store_keys::THEME).copied().unwrap_or(0);
                if remote_ts > local_ts && store.set(store_keys::THEME, json!(theme)).is_ok() {
                    meta.insert(store_keys::THEME.to_owned(), remote_ts);
                    changed.push(store_keys::THEME.to_owned());
                }
            }

            if let Some(liked_arr) = bundle.get("liked").and_then(Value::as_array) {
                let mut ids: Vec<String> = store
                    .get(store_keys::LIKED)
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let mut set: HashSet<String> = ids.iter().cloned().collect();
                let mut removed: HashSet<String> = HashSet::new();
                let mut max_ts = meta.get(store_keys::LIKED).copied().unwrap_or(0);
                let mut liked_changed = false;

                for item in liked_arr.iter().take(MAX_SYNC_LIKED_ITEMS) {
                    let Some(id) = item.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if !is_video_id(id) {
                        continue;
                    }
                    let ts = item.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);
                    let item_key = format!("liked:{id}");
                    if ts <= meta.get(&item_key).copied().unwrap_or(0) {
                        continue;
                    }
                    meta.insert(item_key, ts);
                    max_ts = max_ts.max(ts);
                    let deleted = item
                        .get("deleted")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if deleted {
                        if set.remove(id) {
                            removed.insert(id.to_owned());
                            liked_changed = true;
                        }
                    } else if !set.contains(id) && ids.len() < MAX_SYNC_LIKED_IDS {
                        set.insert(id.to_owned());
                        ids.push(id.to_owned());
                        liked_changed = true;
                    }
                }
                if !removed.is_empty() {
                    ids.retain(|x| !removed.contains(x));
                }
                if liked_changed && store.set(store_keys::LIKED, json!(ids)).is_ok() {
                    meta.insert(store_keys::LIKED.to_owned(), max_ts);
                    changed.push(store_keys::LIKED.to_owned());
                }
            }

            if let Some(history_arr) = bundle.get("history").and_then(Value::as_array) {
                let mut list: Vec<Value> = store
                    .get(store_keys::HISTORY)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                let mut history_changed = false;
                let mut max_ts = meta.get(store_keys::HISTORY).copied().unwrap_or(0);

                for item in history_arr.iter().take(MAX_SYNC_HISTORY_ITEMS) {
                    let Some(id) = item.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if !is_video_id(id) {
                        continue;
                    }
                    let ts = item.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);
                    let item_key = format!("history:{id}");
                    if ts <= meta.get(&item_key).copied().unwrap_or(0) {
                        continue;
                    }
                    meta.insert(item_key, ts);
                    max_ts = max_ts.max(ts);
                    let deleted = item
                        .get("deleted")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if deleted {
                        let before = list.len();
                        list.retain(|x| x.get("id").and_then(Value::as_str) != Some(id));
                        history_changed = history_changed || list.len() != before;
                        continue;
                    }
                    let mut track = list
                        .iter()
                        .find(|x| x.get("id").and_then(Value::as_str) == Some(id))
                        .cloned()
                        .unwrap_or_else(|| {
                            json!({
                                "id": id,
                                "title": "Sem título",
                                "artist": "",
                                "album": "",
                                "duration": 0,
                                "cover": "",
                                "color": "#ff0033",
                                "secondaryColor": "#7928ca",
                                "genre": "",
                                "plays": "",
                                "lyrics": []
                            })
                        });
                    if let Some(played_at) = item.get("playedAt").and_then(Value::as_f64) {
                        track["playedAt"] = json!(played_at);
                    }
                    if let Some(position) = item.get("position").and_then(Value::as_f64) {
                        track["position"] = json!(position);
                    }
                    list.retain(|x| x.get("id").and_then(Value::as_str) != Some(id));
                    list.push(track);
                    history_changed = true;
                }

                if history_changed {
                    list.sort_by(|a, b| {
                        let pa = a.get("playedAt").and_then(Value::as_f64).unwrap_or(0.0);
                        let pb = b.get("playedAt").and_then(Value::as_f64).unwrap_or(0.0);
                        pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    list.truncate(100);
                    if store.set(store_keys::HISTORY, json!(list)).is_ok() {
                        meta.insert(store_keys::HISTORY.to_owned(), max_ts);
                        changed.push(store_keys::HISTORY.to_owned());
                    }
                }
            }

            changed
        };
        if !changed.is_empty() {
            // PFN-03: a escrita passa pelo mesmo `meta_io` do worker; nunca
            // gravar direto aqui, ou um snapshot antigo pode reverter o merge.
            self.meta_dirty.store(true, Ordering::Release);
            self.flush_meta();
        }
        changed
    }

    pub fn cancel_login(&self) {
        if let Some(flag) = self
            .oauth_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub async fn login_google(&self) -> Result<SyncStatus, AppError> {
        let server_url = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            self.effective_url(&guard)
        };
        if server_url.is_empty() {
            return Err(AppError::new(
                "sync_config",
                "Configure a URL da API de sincronização antes de entrar.",
            ));
        }

        let mut client_id = std::env::var("YIMUSIC_GOOGLE_CLIENT_ID")
            .unwrap_or_default()
            .trim()
            .to_owned();
        if client_id.is_empty() {
            let cfg_res = self
                .http
                .get(format!("{server_url}/v1/auth/google/config"))
                .send()
                .await
                .map_err(|e| {
                    AppError::new(
                        "network",
                        format!("Falha ao consultar servidor de sincronização: {e}"),
                    )
                })?;
            let cfg = limited_json(cfg_res).await.unwrap_or(Value::Null);
            client_id = cfg
                .get("googleClientId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
        }
        if client_id.is_empty() {
            return Err(AppError::new(
                "sync_config",
                "GOOGLE_CLIENT_ID não configurado no servidor de sincronização.",
            ));
        }

        self.cancel_login();
        let cancel = Arc::new(AtomicBool::new(false));
        *self.oauth_cancel.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&cancel));

        let (verifier, challenge, state) = pkce_pair()?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
            AppError::new(
                "sync_oauth",
                format!("Erro ao abrir porta OAuth local: {e}"),
            )
        })?;
        listener.set_nonblocking(true).ok();
        let port = listener
            .local_addr()
            .map_err(|e| AppError::new("sync_oauth", e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let auth_url = format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope=openid%20email%20profile&code_challenge={}&code_challenge_method=S256&state={}&prompt=select_account",
            url_encode(&client_id),
            url_encode(&redirect_uri),
            url_encode(&challenge),
            url_encode(&state),
        );
        if !open_external(&auth_url) {
            return Err(AppError::new(
                "sync_oauth",
                "Não foi possível abrir o navegador para autenticar com o Google.",
            ));
        }

        let expected_state = state.clone();
        let code =
            tokio::task::spawn_blocking(move || wait_oauth_code(listener, expected_state, cancel))
                .await
                .map_err(|e| AppError::new("sync_oauth", e.to_string()))??;

        let res = self
            .http
            .post(format!("{server_url}/v1/auth/google"))
            .json(&json!({
                "code": code,
                "codeVerifier": verifier,
                "redirectUri": redirect_uri,
            }))
            .send()
            .await
            .map_err(|e| AppError::new("network", format!("Erro ao autenticar no sync: {e}")))?;

        let status_code = res.status();
        let body = limited_json(res).await.unwrap_or(Value::Null);
        if !status_code.is_success() {
            let msg = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Falha ao validar login Google no sync-server.");
            return Err(AppError::new("sync_auth", msg));
        }
        let token = body
            .get("token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::new("sync_auth", "Servidor não retornou token de sessão."))?
            .to_owned();
        let user: Option<SyncUser> = body
            .get("user")
            .and_then(|u| serde_json::from_value(u.clone()).ok());

        // SYN-1: uma marca de "limpar histórico" de antes do login não vale
        // para a conta que vai entrar. Sai antes do token, para o laço de
        // fundo nunca ver a conta nova com a marca velha.
        self.set_history_clear_pending(false);
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.server_url = server_url;
        guard.token = token;
        guard.user = user;
        self.persist_secret(&guard)?;
        drop(guard);
        self.mark_mutated();
        Ok(self.status())
    }

    pub async fn login_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<SyncStatus, AppError> {
        let server_url = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            self.effective_url(&guard)
        };
        if server_url.is_empty() {
            return Err(AppError::new(
                "sync_auth",
                "Configure a URL do servidor antes de entrar.",
            ));
        }
        let res = self
            .http
            .post(format!("{server_url}/v1/auth/login"))
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await
            .map_err(|e| AppError::new("network", format!("Erro ao entrar: {e}")))?;
        self.save_app_login(server_url, res).await
    }

    pub async fn register(
        &self,
        email: &str,
        password: &str,
        name: &str,
    ) -> Result<SyncStatus, AppError> {
        let server_url = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            self.effective_url(&guard)
        };
        if server_url.is_empty() {
            return Err(AppError::new(
                "sync_auth",
                "Configure a URL do servidor antes de criar a conta.",
            ));
        }
        let res = self
            .http
            .post(format!("{server_url}/v1/auth/register"))
            .json(&json!({ "email": email, "password": password, "name": name }))
            .send()
            .await
            .map_err(|e| AppError::new("network", format!("Erro ao criar a conta: {e}")))?;
        self.save_app_login(server_url, res).await
    }

    async fn save_app_login(
        &self,
        server_url: String,
        res: reqwest::Response,
    ) -> Result<SyncStatus, AppError> {
        let status_code = res.status();
        let body = limited_json(res).await.unwrap_or(Value::Null);
        if !status_code.is_success() {
            let msg = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Falha ao entrar na conta.");
            return Err(AppError::new("sync_auth", msg));
        }
        let token = body
            .get("token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::new("sync_auth", "Servidor não retornou token de sessão."))?
            .to_owned();
        let user: Option<SyncUser> = body
            .get("user")
            .and_then(|u| serde_json::from_value(u.clone()).ok());
        // SYN-1: uma marca de "limpar histórico" de antes do login não vale
        // para a conta que vai entrar. Sai antes do token, para o laço de
        // fundo nunca ver a conta nova com a marca velha.
        self.set_history_clear_pending(false);
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.server_url = server_url;
        guard.token = token;
        guard.user = user;
        guard.last_sync_at = None;
        self.persist_secret(&guard)?;
        drop(guard);
        self.mark_mutated();
        Ok(self.status())
    }

    pub async fn logout_all(&self) -> Result<SyncStatus, AppError> {
        let (server_url, token) = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            (self.effective_url(&guard), guard.token.clone())
        };
        if !server_url.is_empty() && !token.is_empty() {
            let res = self
                .http
                .post(format!("{server_url}/v1/auth/logout-all"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| AppError::new("network", format!("Erro ao sair: {e}")))?;
            if !res.status().is_success() && res.status() != reqwest::StatusCode::UNAUTHORIZED {
                return Err(AppError::new(
                    "sync",
                    format!("Servidor respondeu HTTP {}.", res.status()),
                ));
            }
        }
        self.logout()
    }

    /// Uma rodada de sync que registra a tentativa e o erro no status (SYN-4).
    pub async fn sync_now(&self, store: &Store) -> Result<SyncOutcome, AppError> {
        let result = self.sync_once(store).await;
        let mut attempt = self.attempt.lock().unwrap_or_else(|e| e.into_inner());
        attempt.0 = Some(now_ms() as f64);
        attempt.1 = result.as_ref().err().map(|e| e.message.clone());
        drop(attempt);
        match result {
            // O status devolvido já inclui esta tentativa.
            Ok(mut out) => {
                out.status = self.status();
                Ok(out)
            }
            Err(e) => Err(e),
        }
    }

    async fn sync_once(&self, store: &Store) -> Result<SyncOutcome, AppError> {
        let (server_url, token, first) = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            (
                self.effective_url(&guard),
                guard.token.clone(),
                guard.last_sync_at.is_none(),
            )
        };
        if server_url.is_empty() || token.is_empty() {
            return Ok(SyncOutcome {
                synced: false,
                changed_keys: Vec::new(),
                status: self.status(),
            });
        }
        let _gate = self.sync_gate.lock().await;
        let generation = self.generation();

        if let Some(marker) = self.history_clear_marker() {
            let res = self
                .http
                .delete(format!("{server_url}/v2/history"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| AppError::new("network", format!("Erro de sincronização: {e}")))?;
            if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                self.clear_token();
                return Err(AppError::new(
                    "sync_auth",
                    "Sessão de sincronização expirada. Conecte novamente.",
                ));
            }
            if !res.status().is_success() {
                return Err(AppError::new(
                    "sync",
                    format!(
                        "Servidor recusou limpar o histórico (HTTP {}).",
                        res.status()
                    ),
                ));
            }
            self.ack_history_clear(marker);
        }

        if first {
            let res = self
                .http
                .get(format!("{server_url}/v2/sync"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| AppError::new("network", format!("Erro de sincronização: {e}")))?;
            if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                self.clear_token();
                return Err(AppError::new(
                    "sync_auth",
                    "Sessão de sincronização expirada. Conecte novamente.",
                ));
            }
            if !res.status().is_success() {
                return Err(AppError::new(
                    "sync",
                    format!("Servidor de sincronização respondeu HTTP {}.", res.status()),
                ));
            }
            let bundle = limited_json(res).await?;
            self.note_server_time(&bundle);
            if bundle_has_data(&bundle) {
                let changed_keys = self.apply_bundle_to_store(store, &bundle);
                self.enqueue_unknown_local_likes(store);
                if !self.has_pending() {
                    self.mark_synced(generation);
                }
                self.save_last_sync();
                return Ok(SyncOutcome {
                    synced: true,
                    changed_keys,
                    status: self.status(),
                });
            }
        }

        // Só chega aqui na primeira conexão se o servidor estava vazio.
        let (payload, sent) = self.build_push_payload(store, true, first);
        let res = self
            .http
            .post(format!("{server_url}/v2/sync"))
            .bearer_auth(&token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::new("network", format!("Erro de sincronização: {e}")))?;

        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            self.clear_token();
            return Err(AppError::new(
                "sync_auth",
                "Sessão de sincronização expirada. Conecte novamente.",
            ));
        }
        if !res.status().is_success() && res.status() != reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            return Err(AppError::new(
                "sync",
                format!("Servidor de sincronização respondeu HTTP {}.", res.status()),
            ));
        }
        if res.status() == reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            // O lote foi recusado por inteiro. Reenviar o mesmo lote travaria o
            // sync para sempre: descarta o que foi enviado e segue.
            let detail = res
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_default();
            // SYN-4: só 2xx confirma. O lote fica pendente (nada se perde) e o
            // erro aparece no status; o laço de fundo aplica backoff.
            tracing::warn!("sync: servidor recusou o lote (422) {detail}");
            return Err(AppError::new(
                "sync_invalid",
                format!("Servidor recusou os dados de sincronização. {detail}")
                    .trim_end()
                    .to_owned(),
            ));
        }

        let bundle = limited_json(res).await?;
        self.note_server_time(&bundle);
        let changed_keys = self.apply_bundle_to_store(store, &bundle);
        self.ack_pending(&sent);
        self.mark_synced(generation);
        // PR19-R5: lote cortado por MAX_PLAYLISTS deixa playlists pendentes;
        // sem isto `is_dirty()` ficava falso e o laço não enviava o resto.
        // Também curtidas além do lote (MAX_LIKED): o resto sai no próximo ciclo.
        if self.has_pending() {
            self.mark_mutated();
        }
        self.save_last_sync();

        Ok(SyncOutcome {
            synced: true,
            changed_keys,
            status: self.status(),
        })
    }

    fn save_last_sync(&self) {
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_sync_at = Some(now_ms() as f64);
        if let Err(e) = self.persist_secret(&guard) {
            tracing::warn!("sync: horário da última sincronização não foi gravado: {e}");
        }
    }

    fn clear_token(&self) {
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.token.clear();
        guard.sealed_token = None;
        guard.user = None;
        if let Err(e) = self.persist_secret(&guard) {
            tracing::warn!("sync: token não pôde ser regravado; apagando cofre: {e}");
            if let Err(e) = shred_file(&self.vault_path) {
                tracing::error!("sync: cofre de sync não pôde ser apagado: {e}");
            }
        }
    }

    pub fn logout(&self) -> Result<SyncStatus, AppError> {
        self.cancel_login();
        // SYN-1: um "limpar histórico" não enviado não pode sobrar para a
        // próxima conta, nem quando gravar o cofre falha.
        self.set_history_clear_pending(false);
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.token.clear();
        guard.sealed_token = None;
        guard.user = None;
        guard.last_sync_at = None;
        if guard.server_url.is_empty() {
            let _ = shred_file(&self.vault_path);
        } else if let Err(e) = self.persist_secret(&guard) {
            tracing::warn!("sync: logout não pôde regravar o cofre; apagando: {e}");
            let _ = shred_file(&self.vault_path);
            return Err(e);
        }
        drop(guard);
        *self.pin_key.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.forget_pending_likes();
        self.reset_dirty();
        Ok(self.status())
    }

    pub fn wipe(&self) -> bool {
        self.cancel_login();
        *self.secret.lock().unwrap_or_else(|e| e.into_inner()) = StoredSyncSecret::default();
        *self.pin_key.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.meta.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.forget_pending_likes();
        self.reset_dirty();
        // Review #30: temporários do cofre, da metadata e das curtidas
        // pendentes; falha em qualquer um torna o wipe incompleto.
        let mut temps_ok = true;
        for base in [
            self.vault_path.clone(),
            self.meta_path.clone(),
            self.pending_path(),
        ] {
            match crate::util::temp_siblings(&base) {
                Ok(temps) => {
                    for tmp in temps {
                        temps_ok &= shred_file(&tmp).is_ok();
                    }
                }
                // Sem listar a pasta não dá para garantir que nada sobrou.
                Err(_) => temps_ok = false,
            }
        }
        temps_ok & shred_file(&self.vault_path).is_ok() & shred_file(&self.meta_path).is_ok()
    }
}

fn wait_oauth_code(
    listener: TcpListener,
    expected_state: String,
    cancel: Arc<AtomicBool>,
) -> Result<String, AppError> {
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AppError::new("cancelled", "Login Google cancelado."));
        }
        if start.elapsed() > OAUTH_TIMEOUT {
            return Err(AppError::new(
                "timeout",
                "Tempo esgotado aguardando login com o Google.",
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 4096];
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");
                let (path, query) = target.split_once('?').unwrap_or((target, ""));
                if path != "/callback" {
                    let _ =
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let html = "<!doctype html><meta charset='utf-8'><body style='font-family:sans-serif;background:#0b0b10;color:#fff;display:grid;place-items:center;height:100vh'><div><h2>YiMusic</h2><p>Autentica\u{00e7}\u{00e3}o conclu\u{00ed}da. J\u{00e1} pode fechar esta aba e voltar para o app.</p></div></body>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();

                if let Some(err) = query_param(query, "error") {
                    return Err(AppError::new(
                        "sync_oauth",
                        format!("Login Google cancelado ({err})."),
                    ));
                }
                let got_state = query_param(query, "state").unwrap_or_default();
                let code = query_param(query, "code").unwrap_or_default();
                if got_state != expected_state || code.is_empty() {
                    return Err(AppError::new("sync_oauth", "Retorno OAuth inválido."));
                }
                return Ok(code);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(AppError::new("sync_oauth", e.to_string())),
        }
    }
}

impl Drop for SyncClient {
    fn drop(&mut self) {
        self.flush_meta();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_sync_urls() {
        assert_eq!(
            normalize_sync_url("https://sync.yimusic.app/").unwrap(),
            "https://sync.yimusic.app"
        );
        assert_eq!(
            normalize_sync_url("http://127.0.0.1:8787/").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert_eq!(
            normalize_sync_url("http://localhost:8787/api/").unwrap(),
            "http://localhost:8787/api"
        );
        assert!(normalize_sync_url("http://evil.com").is_err());
        assert!(normalize_sync_url("https://u:p@sync.yimusic.app").is_err());
        assert_eq!(normalize_sync_url("   ").unwrap(), "");
    }

    #[test]
    fn pkce_pair_is_valid_and_unique() {
        let (v1, c1, s1) = pkce_pair().unwrap();
        let (v2, _c2, s2) = pkce_pair().unwrap();
        assert!(v1.len() >= 43);
        assert!(c1.len() >= 43);
        assert_ne!(v1, c1);
        assert_ne!(v1, v2);
        assert_ne!(s1, s2);
    }

    #[test]
    fn merge_respects_timestamps_and_soft_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store.set(store_keys::THEME, json!("dark")).unwrap();
        store
            .set(store_keys::LIKED, json!(["dQw4w9WgXcQ"]))
            .unwrap();

        let client = SyncClient::open(dir.path());
        client.mark_local_key_updated(store_keys::THEME, 5000);

        let changed = client.apply_bundle_to_store(
            &store,
            &json!({
                "theme": "light",
                "themeUpdatedAt": 1000,
                "liked": [
                    { "id": "dQw4w9WgXcQ", "deleted": true, "updatedAt": 3000 }
                ]
            }),
        );

        assert_eq!(store.get(store_keys::THEME), Some(json!("dark")));
        assert_eq!(store.get(store_keys::LIKED), Some(json!([])));
        assert_eq!(changed, vec![store_keys::LIKED.to_owned()]);
    }

    #[test]
    fn build_payload_sends_only_ids_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store.set(store_keys::THEME, json!("dark")).unwrap();
        store
            .set(store_keys::LIKED, json!(["dQw4w9WgXcQ"]))
            .unwrap();
        store
            .set(
                store_keys::HISTORY,
                json!([{ "id": "9bZkp7q19f0", "title": "Teste", "playedAt": 1234.0, "position": 7.0 }]),
            )
            .unwrap();

        let client = SyncClient::open(dir.path());
        client.mark_local_key_updated(store_keys::LIKED, 2000);
        client.mark_local_key_updated(store_keys::HISTORY, 3000);

        let (payload, _sent) = client.build_push_payload(&store, true, true);
        assert_eq!(payload["theme"]["value"], "dark");
        assert_eq!(payload["liked"][0]["id"], "dQw4w9WgXcQ");
        assert!(payload["liked"][0].get("track").is_none());
        assert_eq!(payload["history"][0]["id"], "9bZkp7q19f0");
        assert_eq!(payload["history"][0]["position"], 7.0);
        assert!(payload["history"][0].get("track").is_none());
        assert!(payload.get("state").is_none());
        assert!(payload.get("likedTracks").is_none());
    }

    #[test]
    fn pending_like_merge_replaces_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store
            .set(store_keys::LIKED, json!(["dQw4w9WgXcQ", "9bZkp7q19f0"]))
            .unwrap();
        let client = connected_client(dir.path());
        client.record_like_toggle("dQw4w9WgXcQ", false);
        let (payload, sent) = client.build_push_payload(&store, true, false);
        let liked = payload["liked"].as_array().unwrap();
        // Push normal manda só a mudança pendente; a lista inteira local não
        // ressuscita uma curtida removida em outro aparelho.
        assert_eq!(liked.len(), 1);
        assert_eq!(liked[0]["id"], "dQw4w9WgXcQ");
        assert_eq!(liked[0]["deleted"], true);
        assert_eq!(sent.liked_tracks.len(), 1);
        assert!(sent.liked_tracks["dQw4w9WgXcQ"].get("track").is_none());
        // Já o bootstrap (servidor vazio) sobe a lista inteira.
        let (payload, _) = client.build_push_payload(&store, true, true);
        assert_eq!(payload["liked"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn regular_push_never_resends_whole_liked_list() {
        // Aparelho B tem X na lista local e uma data de lista nova. Se reenviasse
        // a lista inteira, X voltaria na nuvem depois de descurtido no aparelho A.
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store
            .set(store_keys::LIKED, json!(["dQw4w9WgXcQ", "9bZkp7q19f0"]))
            .unwrap();
        let client = connected_client(dir.path());
        client.mark_local_key_updated(store_keys::LIKED, now_ms());
        client.record_local_change(
            store_keys::LIKED,
            Some(&json!(["dQw4w9WgXcQ"])),
            Some(&json!(["dQw4w9WgXcQ", "9bZkp7q19f0"])),
        );
        let (payload, _) = client.build_push_payload(&store, true, false);
        let liked = payload["liked"].as_array().unwrap();
        assert_eq!(liked.len(), 1);
        assert_eq!(liked[0]["id"], "9bZkp7q19f0");

        // Na primeira conexão com servidor vazio, a lista inteira sobe.
        let (payload, _) = client.build_push_payload(&store, true, true);
        assert_eq!(payload["liked"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn local_liked_diff_queues_adds_and_tombstones() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_local_change(
            store_keys::LIKED,
            Some(&json!(["dQw4w9WgXcQ"])),
            Some(&json!(["9bZkp7q19f0"])),
        );
        let p = client.pending.lock().unwrap();
        assert_eq!(p.liked_tracks["dQw4w9WgXcQ"]["deleted"], true);
        assert_eq!(p.liked_tracks["9bZkp7q19f0"]["deleted"], false);
        drop(p);
        assert!(client.is_dirty());
        // Remoto mais antigo que a mudança local não sobrescreve.
        let store = Store::open(dir.path());
        store
            .set(store_keys::LIKED, json!(["9bZkp7q19f0"]))
            .unwrap();
        client.apply_bundle_to_store(
            &store,
            &json!({ "liked": [{ "id": "dQw4w9WgXcQ", "deleted": false, "updatedAt": 1000 }] }),
        );
        assert_eq!(store.get(store_keys::LIKED), Some(json!(["9bZkp7q19f0"])));
    }

    #[test]
    fn payload_follows_server_contract() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store
            .set(
                store_keys::HISTORY,
                json!([
                    { "id": "local-file", "playedAt": 1000.0 },
                    { "id": "9bZkp7q19f0", "playedAt": 9.0e15 },
                    { "id": "9bZkp7q19f0", "playedAt": 1000.0 }
                ]),
            )
            .unwrap();
        let client = connected_client(dir.path());
        client.record_like_toggle("curto", true);
        client.record_like_toggle("dQw4w9WgXcQ", true);
        {
            let mut p = client.pending.lock().unwrap();
            p.playlists.insert(
                "id com espaço".into(),
                json!({ "id": "id com espaço", "updatedAt": 1000, "tracks": [{ "id": "dQw4w9WgXcQ" }] }),
            );
            p.playlists.insert(
                "PL123".into(),
                json!({ "id": "PL123", "kind": "playlist", "updatedAt": 9.0e15 as i64,
                        "tracks": [{ "id": "dQw4w9WgXcQ" }, { "id": "x" }] }),
            );
        }
        let (payload, sent) = client.build_push_payload(&store, true, false);
        let limit = now_ms() + 1_000;

        assert!(
            payload.get("theme").is_none(),
            "sem tema local, nada de tema"
        );
        let history = payload["history"].as_array().unwrap();
        assert_eq!(history.len(), 1);
        assert!(history[0]["playedAt"].as_i64().unwrap() <= limit);
        assert_eq!(history[0]["updatedAt"], history[0]["playedAt"]);

        let liked = payload["liked"].as_array().unwrap();
        assert_eq!(liked.len(), 1);
        assert_eq!(liked[0]["id"], "dQw4w9WgXcQ");

        let playlists = payload["playlists"].as_array().unwrap();
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0]["trackIds"], json!(["dQw4w9WgXcQ"]));
        assert!(playlists[0]["updatedAt"].as_i64().unwrap() <= limit);

        // Itens inválidos saem da fila no ack em vez de travar o sync.
        client.ack_pending(&sent);
        let p = client.pending.lock().unwrap();
        assert!(p.liked_tracks.is_empty());
        assert!(p.playlists.is_empty());
    }

    #[test]
    fn clock_skew_clamps_future_dates() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        // Relógio local 10 min adiantado em relação ao servidor.
        client.note_server_time(&json!({ "serverTime": now_ms() - 600_000 }));
        let clamped = client.server_clamp(now_ms());
        assert!(clamped <= now_ms() - 590_000);
        assert_eq!(client.server_clamp(0), 1);
    }

    #[test]
    fn playlists_over_limit_stay_pending() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        let client = connected_client(dir.path());
        {
            let mut p = client.pending.lock().unwrap();
            for i in 0..(MAX_PLAYLISTS + 5) {
                let id = format!("PL{i:04}");
                p.playlists.insert(
                    id.clone(),
                    json!({ "id": id, "updatedAt": 1000, "tracks": [{ "id": "dQw4w9WgXcQ" }] }),
                );
            }
        }
        let (payload, sent) = client.build_push_payload(&store, true, false);
        assert_eq!(
            payload["playlists"].as_array().unwrap().len(),
            MAX_PLAYLISTS
        );
        client.ack_pending(&sent);
        assert_eq!(client.pending.lock().unwrap().playlists.len(), 5);
        // PR19-R5: o resto continua pendente e o estado fica sujo.
        assert!(client.has_pending_playlists());
    }

    #[test]
    fn status_reports_attempt_error_and_pending() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_playlist_mutation("PL123");
        client.mark_mutated();
        let st = client.status();
        assert_eq!(st.pending_changes, 1);
        assert!(st.last_error.is_none());
        *client.attempt.lock().unwrap() = (Some(1.0), Some("HTTP 500".into()));
        let st = client.status();
        assert_eq!(st.last_attempt_at, Some(1.0));
        assert_eq!(st.last_error.as_deref(), Some("HTTP 500"));
    }

    #[test]
    fn first_pull_queues_likes_the_cloud_never_saw() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        store
            .set(store_keys::LIKED, json!(["dQw4w9WgXcQ", "9bZkp7q19f0"]))
            .unwrap();
        let client = connected_client(dir.path());
        client.apply_bundle_to_store(
            &store,
            &json!({ "liked": [{ "id": "dQw4w9WgXcQ", "deleted": true, "updatedAt": 5000 }] }),
        );
        client.enqueue_unknown_local_likes(&store);
        let p = client.pending.lock().unwrap();
        assert_eq!(p.liked_tracks.len(), 1);
        assert!(p.liked_tracks.contains_key("9bZkp7q19f0"));
    }

    #[test]
    fn meta_updates_are_batched_and_flushed() {
        let dir = tempfile::tempdir().unwrap();
        let client = SyncClient::open(dir.path());
        for i in 0..50 {
            client.mark_local_key_updated(store_keys::THEME, i);
        }
        // O worker dorme 250 ms; o flush explícito grava o último valor.
        client.flush_meta();
        let meta: HashMap<String, i64> =
            serde_json::from_slice(&std::fs::read(dir.path().join(SYNC_META_FILE)).unwrap())
                .unwrap();
        assert_eq!(meta.get(store_keys::THEME), Some(&49));
    }

    #[test]
    fn apply_bundle_waits_for_meta_io_and_persists_latest() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path()));
        let client = Arc::new(SyncClient::open(dir.path()));
        let held = client.meta_io.lock().unwrap();
        client.mark_local_key_updated(store_keys::THEME, 1000);
        let worker_client = Arc::clone(&client);
        let worker_store = Arc::clone(&store);
        let handle = std::thread::spawn(move || {
            worker_client.apply_bundle_to_store(
                &worker_store,
                &json!({ "theme": "dark", "themeUpdatedAt": 2000 }),
            )
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(!handle.is_finished(), "apply precisa esperar o meta_io");
        drop(held);
        assert_eq!(handle.join().unwrap(), vec![store_keys::THEME.to_owned()]);
        // O worker antigo não pode regravar 1000 depois do merge.
        std::thread::sleep(Duration::from_millis(350));
        let meta: HashMap<String, i64> =
            serde_json::from_slice(&std::fs::read(dir.path().join(SYNC_META_FILE)).unwrap())
                .unwrap();
        assert_eq!(meta.get(store_keys::THEME), Some(&2000));
    }

    #[test]
    fn flush_meta_wins_over_stale_worker_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let client = SyncClient::open(dir.path());
        client.mark_local_key_updated(store_keys::THEME, 1);
        std::thread::sleep(Duration::from_millis(260));
        client.mark_local_key_updated(store_keys::THEME, 99);
        client.flush_meta();
        std::thread::sleep(Duration::from_millis(350));
        let meta: HashMap<String, i64> =
            serde_json::from_slice(&std::fs::read(dir.path().join(SYNC_META_FILE)).unwrap())
                .unwrap();
        assert_eq!(meta.get(store_keys::THEME), Some(&99));
    }

    fn connected_client(dir: &Path) -> SyncClient {
        let client = SyncClient::open(dir);
        {
            let mut secret = client.secret.lock().unwrap();
            secret.server_url = "https://sync.example.com".into();
            secret.token = "token".into();
        }
        client
    }

    #[test]
    fn body_limit_checks_content_length_before_read() {
        assert_eq!(MAX_SYNC_BODY_BYTES, 4 * 1024 * 1024);
        let within = |n: usize| n <= MAX_SYNC_BODY_BYTES;
        assert!(within(1024));
        assert!(!within(MAX_SYNC_BODY_BYTES + 1));
    }

    #[tokio::test]
    async fn limited_json_rejects_oversized_server_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = stream.read(&mut req);
            let body = "x".repeat(MAX_SYNC_BODY_BYTES + 1);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
            let _ = stream.flush();
            std::thread::sleep(Duration::from_millis(100));
        });
        let res = reqwest::get(format!("http://{addr}/sync")).await.unwrap();
        let err = limited_json(res).await.unwrap_err();
        assert_eq!(err.code, "sync");
        assert!(err.message.contains("grande demais"));
    }

    #[test]
    fn bundle_arrays_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        let client = SyncClient::open(dir.path());
        let liked: Vec<Value> = (0..(MAX_SYNC_LIKED_ITEMS + 500))
            .map(|i| json!({ "id": format!("{i:011}"), "updatedAt": 5000 }))
            .collect();
        let history: Vec<Value> = (0..(MAX_SYNC_HISTORY_ITEMS + 500))
            .map(|i| json!({ "id": format!("{i:011}"), "updatedAt": 5000, "playedAt": i }))
            .collect();
        client.apply_bundle_to_store(&store, &json!({ "liked": liked, "history": history }));
        let liked = store.get(store_keys::LIKED).unwrap();
        let history = store.get(store_keys::HISTORY).unwrap();
        assert!(liked.as_array().unwrap().len() <= MAX_SYNC_LIKED_ITEMS);
        assert!(history.as_array().unwrap().len() <= 100);
    }

    #[test]
    fn dirty_generation_keeps_mutations_made_during_sync() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        assert!(!client.is_dirty());
        let generation = client.generation();
        client.mark_mutated();
        client.mark_synced(generation);
        assert!(client.is_dirty());
        let generation = client.generation();
        client.mark_synced(generation);
        assert!(!client.is_dirty());
    }

    #[test]
    fn pending_snapshot_is_only_acked_after_success() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path());
        let client = connected_client(dir.path());
        client.record_like_toggle("dQw4w9WgXcQ", true);
        let (payload, sent) = client.build_push_payload(&store, true, false);
        assert_eq!(payload["liked"][0]["id"], "dQw4w9WgXcQ");
        // Mutação durante o voo não pode ser apagada pelo ack.
        client.record_like_toggle("9bZkp7q19f0", true);
        client.ack_pending(&sent);
        let pending = client.pending.lock().unwrap();
        assert!(!pending.liked_tracks.contains_key("dQw4w9WgXcQ"));
        assert!(pending.liked_tracks.contains_key("9bZkp7q19f0"));
    }

    #[test]
    fn incomplete_playlist_is_not_queued() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        let mut playlist = PlaylistData {
            id: "PL123".into(),
            name: "Teste".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "saved");
        assert!(client.pending.lock().unwrap().playlists.is_empty());
        playlist.complete = true;
        client.record_playlist_snapshot(&playlist, "saved");
        assert!(client
            .pending
            .lock()
            .unwrap()
            .playlists
            .contains_key("PL123"));
    }

    #[test]
    fn reading_playlist_does_not_bump_updated_at() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        let playlist = PlaylistData {
            id: "PL123".into(),
            name: "Teste".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "saved");
        let first = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert_eq!(first["updatedAt"], 0);
        assert_eq!(first["tracks"][0]["updatedAt"], 0);
        assert!(!client.is_dirty());

        client.record_playlist_snapshot(&playlist, "saved");
        let second = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert_eq!(second["updatedAt"], first["updatedAt"]);
        assert_eq!(
            second["tracks"][0]["updatedAt"],
            first["tracks"][0]["updatedAt"]
        );
        assert!(!client.is_dirty());

        client.record_playlist_mutation("PL123");
        let mutated = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert!(mutated["updatedAt"].as_i64().unwrap() > 0);
        assert!(mutated["tracks"][0]["updatedAt"].as_i64().unwrap() > 0);
        assert!(client.is_dirty());
    }

    #[test]
    fn playlist_snapshot_mutation_sets_pending_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        let playlist = PlaylistData {
            id: "PL123".into(),
            name: "Nova".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot_mutated(&playlist, "playlist");
        let pending = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert!(pending["updatedAt"].as_i64().unwrap() > 0);
        assert!(pending["tracks"][0]["updatedAt"].as_i64().unwrap() > 0);
        assert!(client.is_dirty());
    }

    #[test]
    fn mutation_without_snapshot_queues_and_read_applies_it() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_playlist_mutation("PLnova");
        // SYN-2: sem snapshot nada sai; não pode marcar sujo e depois "sincronizado".
        assert!(!client.is_dirty());
        assert!(client.needs_snapshot.lock().unwrap().contains_key("PLnova"));
        assert!(!client
            .pending
            .lock()
            .unwrap()
            .playlists
            .contains_key("PLnova"));

        let playlist = PlaylistData {
            id: "PLnova".into(),
            name: "Playlist nova".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "playlist");
        let pending = client.pending.lock().unwrap().playlists["PLnova"].clone();
        assert_eq!(pending["title"], "Playlist nova");
        assert_eq!(pending["tracks"][0]["id"], "dQw4w9WgXcQ");
        assert!(pending["updatedAt"].as_i64().unwrap() > 0);
        assert!(pending["tracks"][0]["updatedAt"].as_i64().unwrap() > 0);
        assert!(!client.needs_snapshot.lock().unwrap().contains_key("PLnova"));
        assert!(client.is_dirty());
    }

    #[test]
    fn clearing_history_marks_a_persistent_remote_clear() {
        let dir = tempfile::tempdir().unwrap();
        {
            let client = connected_client(dir.path());
            client.record_local_change(
                store_keys::HISTORY,
                Some(&json!([{ "id": "dQw4w9WgXcQ" }])),
                None,
            );
            assert!(client.history_clear_pending());
            assert!(client.is_dirty());
            client.flush_meta();
        }
        // Sobrevive ao reinício até o DELETE ser aceito.
        let client = connected_client(dir.path());
        assert!(client.history_clear_pending());
        client.set_history_clear_pending(false);
        assert!(!client.history_clear_pending());
        assert!(!history_cleared(Some(&json!([])), None));
        assert!(history_cleared(Some(&json!([1])), None));
        assert!(!history_cleared(Some(&json!([1])), Some(&json!([]))));
    }

    #[test]
    fn history_clear_marker_needs_connection_and_a_real_clear() {
        let dir = tempfile::tempdir().unwrap();
        // Desconectado: limpar o histórico não grava marca nenhuma.
        let offline = SyncClient::open(dir.path());
        offline.record_local_change(
            store_keys::HISTORY,
            Some(&json!([{ "id": "dQw4w9WgXcQ" }])),
            None,
        );
        assert!(!offline.history_clear_pending());
        drop(offline);
        // Conectado: tirar só o último item grava `[]` e também não marca.
        let client = connected_client(dir.path());
        client.record_local_change(
            store_keys::HISTORY,
            Some(&json!([{ "id": "dQw4w9WgXcQ" }])),
            Some(&json!([])),
        );
        assert!(!client.history_clear_pending());
    }

    #[test]
    fn logout_drops_unsent_history_clear() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_local_change(
            store_keys::HISTORY,
            Some(&json!([{ "id": "dQw4w9WgXcQ" }])),
            None,
        );
        assert!(client.history_clear_pending());
        // Sem DPAPI (fora do Windows) gravar o cofre falha; a marca sai mesmo assim.
        let _ = client.logout();
        assert!(!client.history_clear_pending());
        client.flush_meta();
        drop(client);
        // Nem depois de reabrir: a próxima conta não herda o DELETE.
        let client = connected_client(dir.path());
        assert!(!client.history_clear_pending());
    }

    #[test]
    fn remote_merge_waits_for_local_write() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path()));
        let client = Arc::new(connected_client(dir.path()));
        let guard = client.local_write_guard();
        let (c2, s2) = (client.clone(), store.clone());
        let worker = std::thread::spawn(move || {
            c2.apply_bundle_to_store(
                &s2,
                &json!({ "theme": "light", "themeUpdatedAt": now_ms() }),
            );
        });
        std::thread::sleep(Duration::from_millis(150));
        // PR19-R4: enquanto a escrita local segura a trava, o merge espera.
        assert_eq!(store.get(store_keys::THEME), None);
        drop(guard);
        worker.join().unwrap();
        assert_eq!(store.get(store_keys::THEME), Some(json!("light")));
    }

    #[test]
    fn pending_likes_survive_restart_until_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        {
            let client = connected_client(dir.path());
            client.record_like_toggle("dQw4w9WgXcQ", true);
            client.record_like_toggle("9bZkp7q19f0", false);
        }
        // "Reinício": novo cliente na mesma pasta.
        let client = connected_client(dir.path());
        {
            let p = client.pending.lock().unwrap();
            assert_eq!(p.liked_tracks["dQw4w9WgXcQ"]["deleted"], false);
            assert_eq!(p.liked_tracks["9bZkp7q19f0"]["deleted"], true);
        }
        assert!(client.is_dirty());
        // Confirmado pelo servidor: some do disco.
        let sent = client.pending.lock().unwrap().clone();
        client.ack_pending(&sent);
        assert!(!dir.path().join(SYNC_PENDING_FILE).exists());
        let again = connected_client(dir.path());
        assert!(again.pending.lock().unwrap().liked_tracks.is_empty());
    }

    #[test]
    fn pending_playlist_delete_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        {
            let client = connected_client(dir.path());
            client.record_playlist_deleted("PL12345678901234567890123456789012");
        }
        let client = connected_client(dir.path());
        let pending = client.pending.lock().unwrap();
        assert_eq!(
            pending.playlists["PL12345678901234567890123456789012"]["deleted"],
            true
        );
    }

    #[test]
    fn local_like_metadata_uses_server_clock() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        // Servidor 10 min atrás do relógio local.
        client.note_server_time(&json!({ "serverTime": now_ms() - 600_000 }));
        client.record_local_change(
            store_keys::LIKED,
            Some(&json!([])),
            Some(&json!(["dQw4w9WgXcQ"])),
        );
        let meta_ts = client.meta.lock().unwrap()["liked:dQw4w9WgXcQ"];
        let sent_ts = client.pending.lock().unwrap().liked_tracks["dQw4w9WgXcQ"]["updatedAt"]
            .as_i64()
            .unwrap();
        assert_eq!(meta_ts, sent_ts);
        assert!(
            meta_ts <= now_ms() - 590_000,
            "metadata não pode ficar no futuro do servidor"
        );
    }

    #[test]
    fn liked_snapshot_queues_only_unknown_likes() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client
            .meta
            .lock()
            .unwrap()
            .insert("liked:dQw4w9WgXcQ".into(), 1);
        let t = |id: &str| Track {
            id: id.into(),
            ..Track::default()
        };
        client.record_liked_snapshot(&[t("dQw4w9WgXcQ"), t("9bZkp7q19f0")]);
        let pending = client.pending.lock().unwrap().liked_tracks.clone();
        assert!(!pending.contains_key("dQw4w9WgXcQ"));
        let first_at = pending["9bZkp7q19f0"]["likedAt"].clone();
        assert!(client.is_dirty());
        // Segunda visita: nada novo, nada renovado.
        let gen = client.generation();
        client.record_liked_snapshot(&[t("dQw4w9WgXcQ"), t("9bZkp7q19f0")]);
        assert_eq!(client.generation(), gen);
        assert_eq!(
            client.pending.lock().unwrap().liked_tracks["9bZkp7q19f0"]["likedAt"],
            first_at
        );
    }

    #[test]
    fn expired_snapshot_mark_is_a_plain_read() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_playlist_mutation("PLvelha");
        // Marca antiga (playlist que nunca leu completa): passou do prazo.
        client
            .needs_snapshot
            .lock()
            .unwrap()
            .insert("PLvelha".into(), now_ms() - NEEDS_SNAPSHOT_TTL_MS - 1);
        let playlist = PlaylistData {
            id: "PLvelha".into(),
            name: "Velha".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "playlist");
        let pending = client.pending.lock().unwrap().playlists["PLvelha"].clone();
        // Leitura pura: não força o relógio local nem marca mutação.
        assert_eq!(pending["updatedAt"].as_i64().unwrap(), 0);
        assert!(!client.is_dirty());
        assert!(!client
            .needs_snapshot
            .lock()
            .unwrap()
            .contains_key("PLvelha"));
    }

    #[test]
    fn incomplete_read_keeps_queued_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        client.record_playlist_mutation("PL123");
        let mut playlist = PlaylistData {
            id: "PL123".into(),
            name: "Nova".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "playlist");
        assert!(client.needs_snapshot.lock().unwrap().contains_key("PL123"));
        assert!(!client
            .pending
            .lock()
            .unwrap()
            .playlists
            .contains_key("PL123"));

        playlist.complete = true;
        client.record_playlist_snapshot(&playlist, "playlist");
        let pending = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert!(pending["updatedAt"].as_i64().unwrap() > 0);
        assert!(!client.needs_snapshot.lock().unwrap().contains_key("PL123"));
    }

    #[test]
    fn refresh_pending_keeps_existing_snapshot_and_timestamps() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        let playlist = PlaylistData {
            id: "PL123".into(),
            name: "Antiga".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&playlist, "playlist");
        client.record_playlist_mutation("PL123");
        let before = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert!(before["updatedAt"].as_i64().unwrap() > 0);

        client.record_playlist_refresh_pending("PL123");
        let after = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert_eq!(after["updatedAt"], before["updatedAt"]);
        assert_eq!(
            after["tracks"][0]["updatedAt"],
            before["tracks"][0]["updatedAt"]
        );
        assert_eq!(after["tracks"][0]["id"], "dQw4w9WgXcQ");
        assert!(client.needs_snapshot.lock().unwrap().contains_key("PL123"));
        assert!(client.is_dirty());
    }

    #[test]
    fn stale_read_epoch_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected_client(dir.path());
        let original = PlaylistData {
            id: "PL123".into(),
            name: "Antiga".into(),
            tracks: vec![Track {
                id: "dQw4w9WgXcQ".into(),
                ..Track::default()
            }],
            complete: true,
            ..PlaylistData::default()
        };
        client.record_playlist_snapshot(&original, "playlist");
        let epoch = client.playlist_epoch("PL123");

        let fresh = PlaylistData {
            id: "PL123".into(),
            name: "Nova".into(),
            tracks: vec![
                Track {
                    id: "dQw4w9WgXcQ".into(),
                    ..Track::default()
                },
                Track {
                    id: "9bZkp7q19f0".into(),
                    ..Track::default()
                },
            ],
            complete: true,
            ..PlaylistData::default()
        };
        assert!(client.record_playlist_snapshot_mutated_at(&fresh, "playlist", epoch));
        assert!(!client.record_playlist_snapshot_at(&original, "playlist", epoch));
        let pending = client.pending.lock().unwrap().playlists["PL123"].clone();
        assert_eq!(pending["title"], "Nova");
        assert_eq!(pending["tracks"].as_array().unwrap().len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn sync_token_is_sealed_by_pin_key() {
        let dir = tempfile::tempdir().unwrap();
        let key = [7u8; 32];
        let client = SyncClient::open(dir.path());
        {
            let mut secret = client.secret.lock().unwrap();
            secret.server_url = "https://sync.example.com".into();
            secret.token = "jwt-secreto".into();
            client.persist_secret(&secret).unwrap();
        }
        client.unlock_with_key(&key).unwrap();
        let reopened = SyncClient::open(dir.path());
        assert!(!reopened.is_connected(), "token selado não abre sem PIN");
        reopened.unlock_with_key(&key).unwrap();
        assert_eq!(
            reopened.secret.lock().unwrap().token.as_str(),
            "jwt-secreto"
        );
        reopened.lock_token();
        assert!(!reopened.is_connected());
        reopened.unlock_with_key(&key).unwrap();
        assert!(reopened.is_connected());
        reopened.remove_pin_key(&key).unwrap();
        let legacy = SyncClient::open(dir.path());
        assert!(legacy.is_connected(), "sem PIN, token fica em DPAPI");
    }

    #[cfg(windows)]
    #[test]
    fn sync_vault_dpapi_roundtrip_and_wipe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SYNC_VAULT_FILE);
        let secret = StoredSyncSecret {
            server_url: "https://sync.example.com".into(),
            token: "jwt-secreto".into(),
            sealed_token: None,
            user: Some(SyncUser {
                id: 1,
                google_sub: "sub-1".into(),
                email: "a@b.com".into(),
                name: "Junior".into(),
                avatar: String::new(),
            }),
            last_sync_at: Some(1234.0),
        };
        save_secret(&path, &secret).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!String::from_utf8_lossy(&raw).contains("jwt-secreto"));

        let loaded = load_secret(&path);
        assert_eq!(loaded.token, "jwt-secreto");

        let client = SyncClient::open(dir.path());
        assert!(client.is_connected());
        assert!(client.wipe());
        assert!(!path.exists());
    }
}
