use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use yimusic_types::{Account, AccountStatus, AppError, SearchResult};

use crate::innertube::{account, search, Client, InnertubeError};
use crate::vault::{looks_authenticated, Session, Vault, VaultError};

const SEARCH_CACHE_MAX: usize = 50;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(3 * 60);
const MAX_COOKIE_LEN: usize = 16 * 1024;

pub const REVOKED_MESSAGE: &str = "O Google recusou a sessão salva (HTTP 401) duas vezes. As credenciais locais foram mantidas. Desconecte e entre de novo para confirmar a revogação.";
pub const SIGNED_OUT_MESSAGE: &str = "Sua conta Google está desconectada (a sessão expirou). Entre de novo para ver biblioteca, curtidas e playlists.";

pub fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .take(max * 4)
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect()
}

pub fn normalize_cookie_header(raw: &str) -> Option<String> {
    if raw.len() > MAX_COOKIE_LEN {
        return None;
    }
    let line = raw.trim();
    let line = match line.split_once(':') {
        Some((k, v)) if k.trim().eq_ignore_ascii_case("cookie") => v,
        _ => line,
    };
    let pairs: Vec<String> = line
        .split(';')
        .filter_map(|p| {
            let (k, v) = p.trim().split_once('=')?;
            let (k, v) = (k.trim(), v.trim());
            let name_ok = !k.is_empty()
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.$".contains(&b));
            let value_ok = !v.is_empty()
                && v.bytes()
                    .all(|b| (0x21..0x7f).contains(&b) && b != b';' && b != b',');
            (name_ok && value_ok).then(|| format!("{k}={v}"))
        })
        .collect();
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

pub(crate) struct Inner {
    pub(crate) session: Option<Session>,
    pub(crate) client: Option<Arc<Client>>,
    pub(crate) generation: u64,
    pub(crate) revoked: bool,
    pub(crate) search_cache: VecDeque<(String, Instant, SearchResult)>,
    pub(crate) members: VecDeque<(String, Instant, Vec<yimusic_types::Track>)>,
    pub(crate) removed: HashMap<String, HashMap<String, Instant>>,
    pub(crate) lyrics_cache: VecDeque<(String, yimusic_types::LyricsData)>,
}

pub struct Ytm {
    vault: Vault,
    vault_unreadable: bool,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) playlist_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub(crate) lrclib: crate::lyrics::Lrclib,
    pub(crate) covers: crate::cover::CoverColors,
}

impl Ytm {
    pub fn open(data_dir: &Path, legacy_dir: Option<&Path>) -> Self {
        let vault = Vault::new(data_dir);
        let (session, vault_unreadable) = match vault.load() {
            Ok(Some(s)) => (Some(s), false),
            Ok(None) => (
                legacy_dir.and_then(|d| vault.migrate_from_electron(d)),
                false,
            ),
            Err(VaultError::Unreadable) => (None, true),
            Err(e) => {
                tracing::warn!("cofre: {e}");
                (None, true)
            }
        };
        Self {
            vault,
            vault_unreadable,
            inner: Mutex::new(Inner {
                session,
                client: None,
                generation: 0,
                revoked: false,
                search_cache: VecDeque::new(),
                members: VecDeque::new(),
                removed: HashMap::new(),
                lyrics_cache: VecDeque::new(),
            }),
            playlist_locks: Mutex::new(HashMap::new()),
            lrclib: crate::lyrics::Lrclib::new(),
            covers: crate::cover::CoverColors::new(),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn has_cookie(&self) -> bool {
        matches!(self.lock().session, Some(Session::Cookie(_)))
    }

    pub fn client(&self) -> Result<Arc<Client>, InnertubeError> {
        let mut inner = self.lock();
        if let Some(c) = &inner.client {
            return Ok(Arc::clone(c));
        }
        let cookie = inner
            .session
            .as_ref()
            .and_then(Session::cookie)
            .map(str::to_owned);
        let client = Arc::new(Client::new(cookie, None)?);
        inner.client = Some(Arc::clone(&client));
        Ok(client)
    }

    fn set_session(&self, session: Option<Session>) {
        let mut inner = self.lock();
        inner.session = session;
        inner.client = None;
        inner.generation += 1;
        inner.revoked = false;
        inner.search_cache.clear();
        inner.members.clear();
        inner.removed.clear();
        inner.lyrics_cache.clear();
    }

    fn mark_revoked(&self, generation: u64) -> bool {
        let mut inner = self.lock();
        if inner.generation != generation || inner.session.is_none() {
            return false;
        }
        inner.revoked = true;
        true
    }

    pub fn is_revoked(&self) -> bool {
        self.lock().revoked
    }

    pub async fn account_status_with(&self, _purge: bool) -> AccountStatus {
        let has_session = self.lock().session.is_some();
        if !has_session {
            let reason = if self.vault_unreadable {
                "vault-unreadable"
            } else {
                "no-session"
            };
            return AccountStatus {
                reason: reason.into(),
                ..AccountStatus::default()
            };
        }
        let generation = self.lock().generation;
        let fetch = || async {
            match self.client() {
                Ok(c) => account::fetch(&c).await,
                Err(e) => Err(e),
            }
        };
        let mut result = fetch().await;
        if matches!(&result, Err(e) if e.kind() == "revoked") {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if self.lock().generation == generation {
                result = fetch().await;
            }
        }
        match result {
            Ok(Some(mut acc)) => {
                self.lock().revoked = false;
                self.fill_counts(&mut acc).await;
                AccountStatus {
                    is_connected: true,
                    account: Some(acc),
                    ..AccountStatus::default()
                }
            }
            Ok(None) => AccountStatus {
                reason: "signed-out".into(),
                message: SIGNED_OUT_MESSAGE.into(),
                ..AccountStatus::default()
            },
            Err(e) if e.kind() == "revoked" => {
                // Um 401 pode ser transitório (proxy, endpoint instável). Mantém o
                // cofre e só marca a sessão como suspeita; apagar exige logout.
                let marked = self.mark_revoked(generation);
                AccountStatus {
                    reason: "revoked".into(),
                    message: if marked {
                        REVOKED_MESSAGE.into()
                    } else {
                        SIGNED_OUT_MESSAGE.into()
                    },
                    ..AccountStatus::default()
                }
            }
            Err(e) => AccountStatus {
                reason: e.kind().into(),
                ..AccountStatus::default()
            },
        }
    }

    pub async fn account_status(&self) -> AccountStatus {
        self.account_status_with(true).await
    }

    async fn fill_counts(&self, acc: &mut Account) {
        if let Ok(lib) = self.library().await {
            acc.synced_playlists = lib
                .playlists
                .iter()
                .filter(|p| p.id != "LM" && p.id != "SE")
                .count() as u32;
        }
        if let Ok(liked) = self.liked().await {
            acc.synced_likes = liked.tracks.len() as u32;
        }
    }

    pub fn session(&self) -> Option<Session> {
        self.lock().session.clone()
    }

    pub async fn revoke_remote(session: &Session) -> bool {
        let Ok(http) = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
        else {
            return false;
        };
        match session {
            Session::Cookie(c) => http
                .get("https://accounts.google.com/Logout")
                .header("Cookie", c)
                .header("User-Agent", crate::innertube::client::FALLBACK_USER_AGENT)
                .send()
                .await
                .is_ok_and(|r| r.status().as_u16() < 400),
        }
    }

    pub fn save_cookie(&self, cookie: String) -> Result<(), AppError> {
        let session = Session::Cookie(cookie);
        self.vault.save(&session).map_err(|e| {
            AppError::new(
                "vault",
                format!("Não foi possível selar a sessão no cofre DPAPI: {e}"),
            )
        })?;
        self.set_session(Some(session));
        Ok(())
    }

    pub async fn verify_cookie(cookie: &str) -> Result<Option<Account>, InnertubeError> {
        let probe = Client::new(Some(cookie.to_owned()), None)?;
        account::fetch(&probe).await
    }

    pub async fn import_cookie(&self, raw: &str) -> Result<Account, AppError> {
        let cookie = normalize_cookie_header(raw)
            .filter(|c| c.len() >= 10 && looks_authenticated(c))
            .ok_or_else(|| {
                AppError::new(
                    "invalid",
                    "O cookie não contém tokens de autenticação (SAPISID/SID).",
                )
            })?;
        let probe = Client::new(Some(cookie.clone()), None).map_err(AppError::from)?;
        let account = match account::fetch(&probe).await {
            Ok(Some(acc)) => acc,
            Ok(None) | Err(InnertubeError::Status(_)) | Err(InnertubeError::Parse) => {
                return Err(AppError::new(
                    "invalid",
                    "O Google não confirmou este cookie (sessão expirada ou inválida).",
                ))
            }
            Err(e @ InnertubeError::Network(_)) => {
                let mut err = AppError::from(e);
                err.message =
                    "Sem conexão para validar o cookie. Verifique a internet e tente de novo."
                        .into();
                return Err(err);
            }
            Err(e) => return Err(e.into()),
        };
        let session = Session::Cookie(cookie);
        self.vault.save(&session).map_err(|e| {
            AppError::new(
                "vault",
                format!("Não foi possível selar a sessão no cofre DPAPI: {e}"),
            )
        })?;
        self.set_session(Some(session));
        Ok(account)
    }

    pub fn session_cookie(&self) -> Option<String> {
        self.lock()
            .session
            .as_ref()
            .and_then(Session::cookie)
            .map(str::to_owned)
    }

    pub fn save_rotated_cookie(&self, expected: &str, merged: String) -> bool {
        let mut inner = self.lock();
        if inner.session.as_ref().and_then(Session::cookie) != Some(expected) {
            return false;
        }
        let session = Session::Cookie(merged);
        if let Err(e) = self.vault.save(&session) {
            tracing::warn!("cofre: rotação de cookies não gravada: {e}");
            return false;
        }
        inner.session = Some(session);
        inner.client = None;
        true
    }

    pub fn logout(&self) -> Result<(), AppError> {
        self.vault
            .clear()
            .map_err(|e| AppError::new("vault", e.to_string()))?;
        self.set_session(None);
        Ok(())
    }

    pub async fn search(&self, query: &str) -> Result<SearchResult, InnertubeError> {
        let q = clean_text(query, 200);
        if q.is_empty() {
            return Ok(SearchResult::default());
        }
        let key = {
            let inner = self.lock();
            format!("{}|{}", inner.generation, search::normalize_query(&q))
        };
        {
            let mut inner = self.lock();
            if let Some(pos) = inner
                .search_cache
                .iter()
                .position(|(k, at, _)| *k == key && at.elapsed() < SEARCH_CACHE_TTL)
            {
                let hit = inner.search_cache.remove(pos).expect("posição válida");
                let result = hit.2.clone();
                inner.search_cache.push_back(hit);
                return Ok(result);
            }
        }
        let client = self.client()?;
        let result = search::search(&client, &q).await?;
        let mut inner = self.lock();
        if key.starts_with(&format!("{}|", inner.generation)) {
            inner.search_cache.retain(|(k, _, _)| *k != key);
            inner
                .search_cache
                .push_back((key, Instant::now(), result.clone()));
            while inner.search_cache.len() > SEARCH_CACHE_MAX {
                inner.search_cache.pop_front();
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_header_normalization() {
        assert_eq!(
            normalize_cookie_header("Cookie: SAPISID=a; SID=b").as_deref(),
            Some("SAPISID=a; SID=b")
        );
        assert_eq!(
            normalize_cookie_header("  SAPISID=a ;  ; lixo ; SID=b ").as_deref(),
            Some("SAPISID=a; SID=b")
        );
        assert_eq!(normalize_cookie_header("SAPISID=a\r\nX: y"), None);
        assert_eq!(normalize_cookie_header(""), None);
        assert_eq!(normalize_cookie_header(&"a=b; ".repeat(5000)), None);
    }

    #[test]
    fn clean_text_strips_control_and_limits() {
        assert_eq!(clean_text("  daft\u{0}\n punk  ", 200), "daft punk");
        assert_eq!(clean_text(&"x".repeat(500), 200).len(), 200);
        assert_eq!(clean_text("\u{7}", 10), "");
    }

    #[test]
    fn no_session_reports_reason() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let st = rt.block_on(ytm.account_status());
        assert!(!st.is_connected);
        assert_eq!(st.reason, "no-session");
        assert!(!ytm.has_cookie());
    }

    #[test]
    fn revoked_marks_session_without_erasing_it() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None);
        ytm.set_session(Some(Session::Cookie("SAPISID=a; SID=b".into())));
        let generation = ytm.lock().generation;
        assert!(!ytm.is_revoked());
        assert!(ytm.mark_revoked(generation));
        assert!(ytm.is_revoked());
        assert!(ytm.has_cookie());
        assert!(!ytm.mark_revoked(generation + 1));
        ytm.set_session(None);
        assert!(!ytm.is_revoked());
        assert!(!ytm.has_cookie());
    }
}
