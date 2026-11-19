use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use yimusic_types::{
    store_keys, AppError, PlaylistCard, PlaylistData, SyncOutcome, SyncStatus, SyncUser, Track,
    SYNC_STATE_KEYS,
};

use crate::security::open_external;
use crate::storage::Store;
use crate::util::write_atomic;
use crate::vault::{dpapi, shred_file};

pub const SYNC_VAULT_FILE: &str = "sync.rs.enc";
pub const SYNC_META_FILE: &str = "sync-meta.json";
const MAGIC: &[u8; 4] = b"YMS1";
const HTTP_TIMEOUT: Duration = Duration::from_secs(12);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredSyncSecret {
    server_url: String,
    token: String,
    user: Option<SyncUser>,
    last_sync_at: Option<f64>,
}

impl std::fmt::Debug for StoredSyncSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSyncSecret")
            .field("server_url", &self.server_url)
            .field("has_token", &(!self.token.is_empty()))
            .finish()
    }
}

#[derive(Default)]
struct PendingSnapshots {
    liked_tracks: HashMap<String, Value>,
    playlists: HashMap<String, Value>,
}

pub struct SyncClient {
    vault_path: PathBuf,
    meta_path: PathBuf,
    http: reqwest::Client,
    secret: Mutex<StoredSyncSecret>,
    meta: Mutex<HashMap<String, i64>>,
    pending: Mutex<PendingSnapshots>,
    dirty: AtomicBool,
    oauth_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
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
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            vault_path,
            meta_path,
            http,
            secret: Mutex::new(secret),
            meta: Mutex::new(meta),
            pending: Mutex::new(PendingSnapshots::default()),
            dirty: AtomicBool::new(false),
            oauth_cancel: Mutex::new(None),
        }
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
        SyncStatus {
            connected,
            server_url,
            user: if connected { guard.user.clone() } else { None },
            last_sync_at: guard.last_sync_at,
        }
    }

    pub fn is_connected(&self) -> bool {
        let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        !self.effective_url(&guard).is_empty() && !guard.token.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }

    pub fn set_server_url(&self, raw: &str) -> Result<SyncStatus, AppError> {
        let normalized = normalize_sync_url(raw)?;
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        if guard.server_url != normalized {
            guard.server_url = normalized;
            guard.token.clear();
            guard.user = None;
            guard.last_sync_at = None;
            save_secret(&self.vault_path, &guard)?;
        }
        drop(guard);
        Ok(self.status())
    }

    pub fn mark_local_key_updated(&self, key: &str, ts_ms: i64) {
        if !SYNC_STATE_KEYS.contains(&key) {
            return;
        }
        {
            let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
            meta.insert(key.to_owned(), ts_ms);
            save_meta(&self.meta_path, &meta);
        }
        if self.is_connected() {
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    pub fn record_liked_snapshot(&self, tracks: &[Track]) {
        if !self.is_connected() {
            return;
        }
        let now = now_ms();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for t in tracks.iter().take(2000) {
            if t.id.is_empty() {
                continue;
            }
            p.liked_tracks.insert(
                t.id.clone(),
                json!({
                    "id": t.id,
                    "track": t,
                    "likedAt": now,
                    "updatedAt": now,
                    "deleted": false
                }),
            );
        }
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn record_like_toggle(&self, id: &str, like: bool) {
        if !self.is_connected() || id.is_empty() {
            return;
        }
        let now = now_ms();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.liked_tracks.insert(
            id.to_owned(),
            json!({
                "id": id,
                "deleted": !like,
                "updatedAt": now
            }),
        );
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn record_library_snapshot(&self, playlists: &[PlaylistCard]) {
        if !self.is_connected() {
            return;
        }
        let now = now_ms();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for pl in playlists.iter().take(500) {
            if pl.id.is_empty() {
                continue;
            }
            p.playlists.entry(pl.id.clone()).or_insert_with(|| {
                json!({
                    "id": pl.id,
                    "title": pl.title,
                    "subtitle": pl.subtitle,
                    "cover": pl.cover,
                    "kind": if pl.kind.is_empty() { "playlist" } else { &pl.kind },
                    "browseId": pl.browse_id,
                    "updatedAt": now
                })
            });
        }
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn record_playlist_snapshot(&self, pl: &PlaylistData, kind: &str) {
        if !self.is_connected() || pl.id.is_empty() {
            return;
        }
        let now = now_ms();
        let tracks: Vec<Value> = pl
            .tracks
            .iter()
            .take(2000)
            .enumerate()
            .filter(|(_, t)| !t.id.is_empty())
            .map(|(idx, t)| {
                json!({
                    "id": t.id,
                    "position": idx,
                    "track": t,
                    "addedAt": t.added_at.unwrap_or(now as f64),
                    "updatedAt": now,
                    "deleted": false
                })
            })
            .collect();
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.playlists.insert(
            pl.id.clone(),
            json!({
                "id": pl.id,
                "title": pl.name,
                "description": pl.description,
                "cover": pl.cover,
                "kind": kind,
                "updatedAt": now,
                "tracks": tracks
            }),
        );
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn record_playlist_deleted(&self, playlist_id: &str) {
        if !self.is_connected() || playlist_id.is_empty() {
            return;
        }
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
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn build_push_payload(&self, store: &Store, include_snapshots: bool) -> Value {
        let meta = self.meta.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut state_map = serde_json::Map::new();
        for key in SYNC_STATE_KEYS {
            let updated_at = meta.get(key).copied().unwrap_or(1);
            if let Some(val) = store.get(key) {
                state_map.insert(
                    key.to_owned(),
                    json!({ "value": val, "updatedAt": updated_at }),
                );
            } else if meta.contains_key(key) && key != store_keys::THEME {
                let empty = if key == store_keys::LYRICS_OFFSETS || key == store_keys::PREFS {
                    json!({})
                } else {
                    json!([])
                };
                state_map.insert(
                    key.to_owned(),
                    json!({ "value": empty, "updatedAt": updated_at }),
                );
            }
        }

        let play_history: Vec<Value> = store
            .get(store_keys::HISTORY)
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .take(100)
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.to_owned();
                if id.is_empty() {
                    return None;
                }
                let played_at = item
                    .get("playedAt")
                    .or_else(|| item.get("played_at"))
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| now_ms() as f64);
                let position = item.get("position").and_then(Value::as_f64).unwrap_or(0.0);
                Some(json!({
                    "id": id,
                    "track": item,
                    "playedAt": played_at,
                    "position": position
                }))
            })
            .collect();

        let mut payload = serde_json::Map::new();
        payload.insert("state".into(), Value::Object(state_map));
        if !play_history.is_empty() {
            payload.insert("playHistory".into(), Value::Array(play_history));
        }

        if include_snapshots {
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if !p.liked_tracks.is_empty() {
                let list: Vec<Value> = p.liked_tracks.drain().map(|(_, v)| v).collect();
                payload.insert("likedTracks".into(), Value::Array(list));
            }
            if !p.playlists.is_empty() {
                let list: Vec<Value> = p.playlists.drain().map(|(_, v)| v).collect();
                payload.insert("playlists".into(), Value::Array(list));
            }
        }
        Value::Object(payload)
    }

    pub fn apply_bundle_to_store(&self, store: &Store, bundle: &Value) -> Vec<String> {
        let mut meta = self.meta.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = Vec::new();

        if let Some(state_obj) = bundle.get("state").and_then(Value::as_object) {
            for key in SYNC_STATE_KEYS {
                let Some(entry) = state_obj.get(key) else {
                    continue;
                };
                let remote_ts = entry.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);
                let local_ts = meta.get(key).copied().unwrap_or(0);
                if remote_ts <= local_ts {
                    continue;
                }
                if let Some(val) = entry.get("value") {
                    if store.set(key, val.clone()).is_ok() {
                        meta.insert(key.to_owned(), remote_ts);
                        changed.push(key.to_owned());
                    }
                }
            }
        }

        if let Some(liked_arr) = bundle.get("likedTracks").and_then(Value::as_array) {
            let local_ts = meta.get(store_keys::LIKED).copied().unwrap_or(0);
            let mut max_ts = local_ts;
            let mut ids: Vec<String> = store
                .get(store_keys::LIKED)
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            let mut set: HashSet<String> = ids.iter().cloned().collect();
            let mut liked_changed = false;

            for item in liked_arr {
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let ts = item.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);
                if ts <= local_ts {
                    continue;
                }
                max_ts = max_ts.max(ts);
                let deleted = item
                    .get("deleted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if deleted {
                    if set.remove(id) {
                        ids.retain(|x| x != id);
                        liked_changed = true;
                    }
                } else if set.insert(id.to_owned()) {
                    ids.push(id.to_owned());
                    liked_changed = true;
                }
            }
            if liked_changed && store.set(store_keys::LIKED, json!(ids)).is_ok() {
                meta.insert(store_keys::LIKED.to_owned(), max_ts);
                if !changed.iter().any(|k| k == store_keys::LIKED) {
                    changed.push(store_keys::LIKED.to_owned());
                }
            }
        }

        if !changed.is_empty() {
            save_meta(&self.meta_path, &meta);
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
            let cfg: Value = cfg_res.json().await.unwrap_or(Value::Null);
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
        let body: Value = res.json().await.unwrap_or(Value::Null);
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

        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.server_url = server_url;
        guard.token = token;
        guard.user = user;
        save_secret(&self.vault_path, &guard)?;
        drop(guard);
        self.dirty.store(true, Ordering::Relaxed);
        Ok(self.status())
    }

    pub async fn sync_now(&self, store: &Store) -> Result<SyncOutcome, AppError> {
        let (server_url, token) = {
            let guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            (self.effective_url(&guard), guard.token.clone())
        };
        if server_url.is_empty() || token.is_empty() {
            return Ok(SyncOutcome {
                synced: false,
                changed_keys: Vec::new(),
                status: self.status(),
            });
        }
        let payload = self.build_push_payload(store, true);
        let res = self
            .http
            .post(format!("{server_url}/v1/sync"))
            .bearer_auth(&token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::new("network", format!("Erro de sincronização: {e}")))?;

        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            guard.token.clear();
            guard.user = None;
            let _ = save_secret(&self.vault_path, &guard);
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

        let bundle: Value = res
            .json()
            .await
            .map_err(|e| AppError::new("sync", format!("Resposta inválida do sync: {e}")))?;
        let changed_keys = self.apply_bundle_to_store(store, &bundle);
        self.dirty.store(false, Ordering::Relaxed);

        {
            let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            guard.last_sync_at = Some(now_ms() as f64);
            let _ = save_secret(&self.vault_path, &guard);
        }

        Ok(SyncOutcome {
            synced: true,
            changed_keys,
            status: self.status(),
        })
    }

    pub fn logout(&self) -> Result<SyncStatus, AppError> {
        self.cancel_login();
        let mut guard = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        guard.token.clear();
        guard.user = None;
        guard.last_sync_at = None;
        if guard.server_url.is_empty() {
            let _ = shred_file(&self.vault_path);
        } else {
            save_secret(&self.vault_path, &guard)?;
        }
        drop(guard);
        self.dirty.store(false, Ordering::Relaxed);
        Ok(self.status())
    }

    pub fn wipe(&self) -> bool {
        self.cancel_login();
        *self.secret.lock().unwrap_or_else(|e| e.into_inner()) = StoredSyncSecret::default();
        self.meta.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.dirty.store(false, Ordering::Relaxed);
        shred_file(&self.vault_path).is_ok() & shred_file(&self.meta_path).is_ok()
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

        let client = SyncClient::open(dir.path());
        client.mark_local_key_updated(store_keys::THEME, 5000);

        let changed = client.apply_bundle_to_store(
            &store,
            &json!({
                "state": {
                    "theme": { "value": "light", "updatedAt": 1000 },
                    "liked": { "value": ["dQw4w9WgXcQ"], "updatedAt": 2000 }
                },
                "likedTracks": [
                    { "id": "dQw4w9WgXcQ", "deleted": true, "updatedAt": 3000 }
                ]
            }),
        );

        assert_eq!(store.get(store_keys::THEME), Some(json!("dark")));
        assert_eq!(store.get(store_keys::LIKED), Some(json!([])));
        assert_eq!(changed, vec![store_keys::LIKED.to_owned()]);
    }

    #[cfg(windows)]
    #[test]
    fn sync_vault_dpapi_roundtrip_and_wipe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SYNC_VAULT_FILE);
        let secret = StoredSyncSecret {
            server_url: "https://sync.example.com".into(),
            token: "jwt-secreto".into(),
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
