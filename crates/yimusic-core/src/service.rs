use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use yimusic_types::{
    Account, AccountStatus, AppError, HomeData, LibraryData, PlaylistData, SearchResult, Track,
};
use zeroize::Zeroizing;

use crate::innertube::{account, pages, search, Client, InnertubeError};
use crate::vault::{looks_authenticated, Session, Vault, VaultError, VaultKind};

const SEARCH_CACHE_MAX: usize = 50;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(3 * 60);
const PAGE_TTL: Duration = Duration::from_secs(30);
const PAGE_LOCKS_MAX: usize = 64;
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

struct PageSlot<T> {
    at: Instant,
    value: T,
}

/// SYN-11: cache curto por página com single-flight e stale-while-revalidate.
/// Chaves incluem o id; o cache é limpo quando a sessão/geração muda.
#[derive(Clone, Default)]
pub(crate) struct PageCache {
    home: Arc<Mutex<Option<PageSlot<HomeData>>>>,
    library: Arc<Mutex<Option<PageSlot<LibraryData>>>>,
    playlists: Arc<Mutex<HashMap<String, PageSlot<PlaylistData>>>>,
    locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    epoch: Arc<AtomicU64>,
    playlist_epochs: Arc<Mutex<HashMap<String, u64>>>,
}

impl PageCache {
    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn playlist_epoch(&self, pid: &str) -> u64 {
        self.playlist_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(pid)
            .copied()
            .unwrap_or(0)
    }

    fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        if locks.len() > PAGE_LOCKS_MAX {
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Arc::clone(locks.entry(key.to_owned()).or_default())
    }

    fn clear(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.playlist_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.home.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.library.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.playlists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn invalidate_playlist(&self, pid: &str) {
        {
            let mut epochs = self
                .playlist_epochs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let epoch = epochs.entry(pid.to_owned()).or_default();
            *epoch = epoch.saturating_add(1);
        }
        let prefix = format!("{pid}|");
        self.playlists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| !key.starts_with(&prefix));
    }

    fn invalidate_library(&self) {
        *self.library.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn home(&self) -> Option<PageSlot<HomeData>> {
        self.home
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|slot| PageSlot {
                at: slot.at,
                value: slot.value.clone(),
            })
    }

    fn set_home(&self, epoch: u64, value: HomeData) {
        let mut slot = self.home.lock().unwrap_or_else(|e| e.into_inner());
        if epoch != self.epoch() {
            return;
        }
        *slot = Some(PageSlot {
            at: Instant::now(),
            value,
        });
    }

    fn library(&self) -> Option<PageSlot<LibraryData>> {
        self.library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|slot| PageSlot {
                at: slot.at,
                value: slot.value.clone(),
            })
    }

    fn set_library(&self, epoch: u64, value: LibraryData) {
        let mut slot = self.library.lock().unwrap_or_else(|e| e.into_inner());
        if epoch != self.epoch() {
            return;
        }
        *slot = Some(PageSlot {
            at: Instant::now(),
            value,
        });
    }

    fn playlist(&self, key: &str) -> Option<PageSlot<PlaylistData>> {
        self.playlists
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .map(|slot| PageSlot {
                at: slot.at,
                value: slot.value.clone(),
            })
    }

    fn set_playlist(
        &self,
        epoch: u64,
        playlist_epoch: u64,
        pid: &str,
        key: String,
        value: PlaylistData,
    ) {
        let mut cache = self.playlists.lock().unwrap_or_else(|e| e.into_inner());
        if epoch != self.epoch() || playlist_epoch != self.playlist_epoch(pid) {
            return;
        }
        if cache.len() > PAGE_LOCKS_MAX {
            cache.retain(|_, slot| slot.at.elapsed() < PAGE_TTL * 10);
        }
        cache.insert(
            key,
            PageSlot {
                at: Instant::now(),
                value,
            },
        );
    }
}

pub(crate) struct Inner {
    pub(crate) session: Option<Session>,
    pub(crate) client: Option<Arc<Client>>,
    pub(crate) generation: u64,
    pub(crate) revoked: bool,
    pub(crate) search_cache: VecDeque<(String, Instant, SearchResult)>,
    pub(crate) members: VecDeque<(String, Instant, Vec<yimusic_types::Track>)>,
    pub(crate) added: HashMap<String, Vec<(Track, Instant)>>,
    pub(crate) removed: HashMap<String, HashMap<String, Instant>>,
    pub(crate) lyrics_cache: VecDeque<(String, yimusic_types::LyricsData)>,
    /// SYN-12: contagens alimentadas pelas páginas já carregadas; o status não
    /// dispara 27 requests só para contá-las.
    pub(crate) synced_playlists: Option<u32>,
    pub(crate) synced_likes: Option<u32>,
}

pub struct Ytm {
    vault: Vault,
    legacy_dir: Option<PathBuf>,
    vault_unreadable: AtomicBool,
    vault_locked: AtomicBool,
    pin_removal: AtomicBool,
    vault_key: Mutex<Option<Zeroizing<[u8; 32]>>>,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) playlist_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub(crate) search_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub(crate) pages: PageCache,
    pub(crate) lrclib: crate::lyrics::Lrclib,
    pub(crate) covers: crate::cover::CoverColors,
}

impl Ytm {
    /// `pin_active` vem do arquivo de segurança. Com PIN, a sessão só é
    /// carregada depois do unlock (`unlock_vault`), nunca no boot.
    pub fn open(
        data_dir: &Path,
        legacy_dir: Option<&Path>,
        pin_active: bool,
    ) -> Result<Self, AppError> {
        let vault = Vault::new(data_dir);
        let mut vault_unreadable = false;
        let mut vault_locked = pin_active;
        let session = if pin_active {
            None
        } else {
            match vault.kind() {
                Ok(VaultKind::PinProtected) => {
                    vault_unreadable = true;
                    vault_locked = true;
                    tracing::warn!("cofre: protegido por PIN, mas nenhum PIN está configurado");
                    None
                }
                Err(e) => {
                    vault_unreadable = true;
                    tracing::warn!("cofre: {e}");
                    None
                }
                Ok(VaultKind::Legacy) => match vault.load() {
                    Ok(s) => s,
                    Err(e) => {
                        vault_unreadable = true;
                        tracing::warn!("cofre: {e}");
                        None
                    }
                },
                Ok(VaultKind::Missing) => legacy_dir.and_then(|d| vault.migrate_from_electron(d)),
            }
        };
        let lrclib = crate::lyrics::Lrclib::new()
            .map_err(|e| AppError::new("network", format!("cliente HTTP de letras: {e}")))?;
        let covers = crate::cover::CoverColors::new()
            .map_err(|e| AppError::new("network", format!("cliente HTTP de capas: {e}")))?;
        Ok(Self {
            vault,
            legacy_dir: legacy_dir.map(Path::to_path_buf),
            vault_unreadable: AtomicBool::new(vault_unreadable),
            vault_locked: AtomicBool::new(vault_locked),
            pin_removal: AtomicBool::new(false),
            vault_key: Mutex::new(None),
            inner: Mutex::new(Inner {
                session,
                client: None,
                generation: 0,
                revoked: false,
                search_cache: VecDeque::new(),
                members: VecDeque::new(),
                added: HashMap::new(),
                removed: HashMap::new(),
                lyrics_cache: VecDeque::new(),
                synced_playlists: None,
                synced_likes: None,
            }),
            playlist_locks: Mutex::new(HashMap::new()),
            search_locks: Mutex::new(HashMap::new()),
            pages: PageCache::default(),
            lrclib,
            covers,
        })
    }

    fn key_slot(&self) -> std::sync::MutexGuard<'_, Option<Zeroizing<[u8; 32]>>> {
        self.vault_key.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take_key_snapshot(&self) -> Option<Zeroizing<[u8; 32]>> {
        self.key_slot().as_ref().map(|k| Zeroizing::new(**k))
    }

    fn bump_session_locked(&self, inner: &mut Inner) {
        inner.client = None;
        inner.generation = inner.generation.wrapping_add(1);
        inner.revoked = false;
        inner.search_cache.clear();
        inner.members.clear();
        inner.added.clear();
        inner.removed.clear();
        inner.lyrics_cache.clear();
        inner.synced_playlists = None;
        inner.synced_likes = None;
        self.pages.clear();
    }

    fn clear_session_locked(&self, inner: &mut Inner) {
        inner.session = None;
        self.bump_session_locked(inner);
    }

    fn install_session_locked(&self, inner: &mut Inner, session: Option<Session>) {
        inner.session = session;
        self.bump_session_locked(inner);
    }

    pub fn is_vault_locked(&self) -> bool {
        self.vault_locked.load(Ordering::Relaxed)
    }

    pub fn vault_present(&self) -> bool {
        self.vault.exists()
    }

    /// SEC-24: formato real do arquivo do cofre (para o status de segurança).
    pub fn vault_kind(&self) -> Option<crate::vault::VaultKind> {
        self.vault.kind().ok()
    }

    /// Abre o cofre com a chave derivada do PIN. Migra explicitamente o
    /// formato legado (DPAPI puro) para o envelope AES-256-GCM.
    pub fn unlock_vault(&self, key: &[u8; 32]) -> Result<(), VaultError> {
        let mut inner = self.lock();
        let session = match self.vault.kind()? {
            VaultKind::PinProtected => self.vault.load_with_key(key)?,
            VaultKind::Legacy => {
                let session = self.vault.load()?;
                if let Some(session) = &session {
                    self.vault.save_with_key(session, key)?;
                } else if let Some(dir) = &self.legacy_dir {
                    if let Some(imported) = self.vault.migrate_from_electron_with_key(dir, key)? {
                        *self.key_slot() = Some(Zeroizing::new(*key));
                        self.vault_locked.store(false, Ordering::Relaxed);
                        self.vault.mark_migration_done();
                        self.install_session_locked(&mut inner, Some(imported));
                        return Ok(());
                    }
                }
                session
            }
            VaultKind::Missing => {
                if let Some(dir) = &self.legacy_dir {
                    self.vault.migrate_from_electron_with_key(dir, key)?
                } else {
                    None
                }
            }
        };
        *self.key_slot() = Some(Zeroizing::new(*key));
        self.vault_locked.store(false, Ordering::Relaxed);
        self.vault.mark_migration_done();
        self.install_session_locked(&mut inner, session);
        Ok(())
    }

    /// Chamado depois de configurar ou trocar o PIN. Se o cofre ainda está no
    /// formato legado, grava o envelope com a chave atual.
    pub fn adopt_vault_key(&self, key: &[u8; 32]) -> Result<(), VaultError> {
        let _inner = self.lock();
        *self.key_slot() = Some(Zeroizing::new(*key));
        match self.vault.kind()? {
            VaultKind::Legacy => {
                if let Some(session) = self.vault.load()? {
                    self.vault.save_with_key(&session, key)?;
                }
            }
            VaultKind::PinProtected => {}
            VaultKind::Missing => {}
        }
        // O arquivo DPAPI antigo não pode sobreviver à criação do envelope com
        // PIN; sem isto o cookie continua legível sem o PIN.
        if !self.vault.shred_sibling_electron_credentials() {
            return Err(VaultError::Io(std::io::Error::other(
                "não foi possível remover as credenciais legadas; PIN não aplicado",
            )));
        }
        Ok(())
    }

    /// Reverte o cofre para DPAPI puro antes de remover o PIN.
    pub fn downgrade_vault_to_legacy(&self, key: &[u8; 32]) -> Result<(), VaultError> {
        let _inner = self.lock();
        if self.vault.kind()? == VaultKind::PinProtected {
            self.vault.downgrade_to_legacy(key)?;
        }
        Ok(())
    }

    pub fn clear_vault_key(&self) {
        let _inner = self.lock();
        *self.key_slot() = None;
    }

    /// Bloqueia o cofre: descarta sessão, cliente e chave da memória.
    pub fn lock_vault(&self) {
        let mut inner = self.lock();
        self.clear_session_locked(&mut inner);
        *self.key_slot() = None;
        self.pin_removal.store(false, Ordering::Relaxed);
        self.vault_locked.store(true, Ordering::Relaxed);
        drop(inner);
    }

    /// Estado após purga completa: sem PIN, sem sessão, sem chave e sem a
    /// trava de cofre — o próximo login precisa funcionar sem reiniciar.
    pub fn reset_vault_state(&self) {
        let mut inner = self.lock();
        self.clear_session_locked(&mut inner);
        *self.key_slot() = None;
        self.pin_removal.store(false, Ordering::Relaxed);
        self.vault_locked.store(false, Ordering::Relaxed);
        self.vault_unreadable.store(false, Ordering::Relaxed);
        drop(inner);
    }

    /// Marca uma remoção de PIN em andamento. Enquanto ativo, rotações e
    /// logins não podem gravar o cofre.
    pub fn begin_pin_removal(&self) -> bool {
        let _inner = self.lock();
        self.pin_removal
            .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    pub fn end_pin_removal(&self, clear_key: bool) {
        let _inner = self.lock();
        if clear_key {
            *self.key_slot() = None;
        }
        self.pin_removal.store(false, Ordering::Relaxed);
    }

    fn save_session(&self, session: &Session) -> Result<(), VaultError> {
        if self.pin_removal.load(Ordering::Relaxed) {
            return Err(VaultError::Locked);
        }
        let key = self.take_key_snapshot();
        match key.as_deref() {
            Some(key) => self.vault.save_with_key(session, key),
            None if self.vault_locked.load(Ordering::Relaxed) => Err(VaultError::Locked),
            None => self.vault.save(session),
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
            .map(|c| Zeroizing::new(c.to_owned()));
        let client = Arc::new(Client::new(cookie.as_ref().map(|c| c.to_string()), None)?);
        inner.client = Some(Arc::clone(&client));
        Ok(client)
    }

    pub fn session_generation(&self) -> u64 {
        self.lock().generation
    }

    #[cfg(test)]
    fn set_session(&self, session: Option<Session>) {
        let mut inner = self.lock();
        self.install_session_locked(&mut inner, session);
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
            let reason = if self.vault_unreadable.load(Ordering::Relaxed) {
                "vault-unreadable"
            } else if self.is_vault_locked() {
                "vault-locked"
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
                self.fill_counts(&mut acc);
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

    /// SYN-12: sem rede. Usa as contagens que já vieram de `library()`/`liked()`
    /// e deixa o status responder sem varrer a biblioteca inteira.
    fn fill_counts(&self, acc: &mut Account) {
        let inner = self.lock();
        acc.synced_playlists = inner.synced_playlists.unwrap_or(0);
        acc.synced_likes = inner.synced_likes.unwrap_or(0);
    }

    pub(crate) fn record_playlist_count(&self, count: u32) {
        self.lock().synced_playlists = Some(count);
    }

    pub(crate) fn record_likes_count(&self, count: u32) {
        self.lock().synced_likes = Some(count);
    }

    pub(crate) async fn cached_home(&self) -> Result<HomeData, InnertubeError> {
        if let Some(slot) = self.pages.home() {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
            if slot.at.elapsed() < PAGE_TTL * 10 {
                if let Ok(client) = self.client() {
                    let cache = self.pages.clone();
                    let epoch = cache.epoch();
                    tokio::spawn(async move {
                        let lock = cache.lock_for("home");
                        let _guard = lock.lock().await;
                        if cache
                            .home()
                            .is_some_and(|slot| slot.at.elapsed() < PAGE_TTL)
                        {
                            return;
                        }
                        if let Ok(data) = pages::home(&client).await {
                            cache.set_home(epoch, data);
                        }
                    });
                }
                return Ok(slot.value);
            }
        }
        let lock = self.pages.lock_for("home");
        let _guard = lock.lock().await;
        if let Some(slot) = self.pages.home() {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
        }
        let epoch = self.pages.epoch();
        let client = self.client()?;
        let data = pages::home(&client).await?;
        self.pages.set_home(epoch, data.clone());
        Ok(data)
    }

    pub(crate) async fn cached_library(&self) -> Result<LibraryData, InnertubeError> {
        if let Some(slot) = self.pages.library() {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
            if slot.at.elapsed() < PAGE_TTL * 10 {
                if let Ok(client) = self.client() {
                    let cache = self.pages.clone();
                    let epoch = cache.epoch();
                    tokio::spawn(async move {
                        let lock = cache.lock_for("library");
                        let _guard = lock.lock().await;
                        if cache
                            .library()
                            .is_some_and(|slot| slot.at.elapsed() < PAGE_TTL)
                        {
                            return;
                        }
                        if let Ok(data) = pages::library(&client).await {
                            cache.set_library(epoch, data);
                        }
                    });
                }
                return Ok(slot.value);
            }
        }
        let lock = self.pages.lock_for("library");
        let _guard = lock.lock().await;
        if let Some(slot) = self.pages.library() {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
        }
        let epoch = self.pages.epoch();
        let client = self.client()?;
        let data = pages::library(&client).await?;
        self.pages.set_library(epoch, data.clone());
        Ok(data)
    }

    pub fn invalidate_playlist_page(&self, pid: &str) {
        self.pages.invalidate_playlist(pid);
    }

    pub(crate) fn invalidate_library_page(&self) {
        self.pages.invalidate_library();
    }

    pub(crate) async fn cached_playlist(
        &self,
        client: &Client,
        pid: &str,
        hidden: &std::collections::HashSet<String>,
    ) -> Result<PlaylistData, InnertubeError> {
        let mut ids: Vec<&str> = hidden.iter().map(String::as_str).collect();
        ids.sort_unstable();
        let key = format!("{pid}|{}", ids.join(","));
        if let Some(slot) = self.pages.playlist(&key) {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
            if slot.at.elapsed() < PAGE_TTL * 10 {
                let cache = self.pages.clone();
                let epoch = cache.epoch();
                let playlist_epoch = cache.playlist_epoch(pid);
                let client = Arc::new(Client::new(self.session_cookie(), None)?);
                let hidden = hidden.clone();
                let task_key = key.clone();
                let task_pid = pid.to_owned();
                tokio::spawn(async move {
                    let lock = cache.lock_for(&task_key);
                    let _guard = lock.lock().await;
                    if cache
                        .playlist(&task_key)
                        .is_some_and(|slot| slot.at.elapsed() < PAGE_TTL)
                    {
                        return;
                    }
                    if let Ok(data) = pages::playlist(&client, &task_pid, &hidden).await {
                        cache.set_playlist(epoch, playlist_epoch, &task_pid, task_key, data);
                    }
                });
                return Ok(slot.value);
            }
        }
        let lock = self.pages.lock_for(&key);
        let _guard = lock.lock().await;
        if let Some(slot) = self.pages.playlist(&key) {
            if slot.at.elapsed() < PAGE_TTL {
                return Ok(slot.value);
            }
        }
        let epoch = self.pages.epoch();
        let playlist_epoch = self.pages.playlist_epoch(pid);
        let data = pages::playlist(client, pid, hidden).await?;
        self.pages
            .set_playlist(epoch, playlist_epoch, pid, key, data.clone());
        Ok(data)
    }

    fn search_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.search_locks.lock().unwrap_or_else(|e| e.into_inner());
        if locks.len() > PAGE_LOCKS_MAX {
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Arc::clone(locks.entry(key.to_owned()).or_default())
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
                .header("Cookie", c.as_str())
                .header("User-Agent", crate::innertube::client::FALLBACK_USER_AGENT)
                .send()
                .await
                .is_ok_and(|r| r.status().as_u16() < 400),
        }
    }

    pub fn save_cookie(
        &self,
        cookie: Zeroizing<String>,
        expected_generation: u64,
    ) -> Result<(), AppError> {
        self.store_session(Session::Cookie(cookie), expected_generation)
    }

    fn store_session(&self, session: Session, expected_generation: u64) -> Result<(), AppError> {
        let mut inner = self.lock();
        if inner.generation != expected_generation {
            return Err(AppError::new(
                "stale",
                "A sessão mudou durante o login. Tente de novo.",
            ));
        }
        if self.vault_locked.load(Ordering::Relaxed) {
            return Err(AppError::new("locked", "O app está bloqueado."));
        }
        self.save_session(&session).map_err(|e| {
            AppError::new(
                "vault",
                format!("Não foi possível selar a sessão no cofre: {e}"),
            )
        })?;
        self.install_session_locked(&mut inner, Some(session));
        Ok(())
    }

    pub async fn verify_cookie(cookie: &str) -> Result<Option<Account>, InnertubeError> {
        let probe = Client::new(Some(cookie.to_owned()), None)?;
        account::fetch(&probe).await
    }

    pub async fn import_cookie(
        &self,
        raw: &str,
        expected_generation: u64,
    ) -> Result<Account, AppError> {
        let cookie = Zeroizing::new(
            normalize_cookie_header(raw)
                .filter(|c| c.len() >= 10 && looks_authenticated(c))
                .ok_or_else(|| {
                    AppError::new(
                        "invalid",
                        "O cookie não contém tokens de autenticação (SAPISID/SID).",
                    )
                })?,
        );
        let probe = Client::new(Some(cookie.to_string()), None).map_err(AppError::from)?;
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
        self.store_session(Session::Cookie(cookie), expected_generation)?;
        Ok(account)
    }

    pub fn session_cookie(&self) -> Option<String> {
        self.session_cookie_with_generation()
            .map(|(cookie, _)| cookie)
    }

    pub fn session_cookie_with_generation(&self) -> Option<(String, u64)> {
        let inner = self.lock();
        inner
            .session
            .as_ref()
            .and_then(Session::cookie)
            .map(|c| (c.to_owned(), inner.generation))
    }

    pub fn save_rotated_cookie(
        &self,
        expected: &str,
        expected_generation: u64,
        merged: String,
    ) -> bool {
        let mut inner = self.lock();
        if inner.generation != expected_generation {
            return false;
        }
        if inner.session.as_ref().and_then(Session::cookie) != Some(expected) {
            return false;
        }
        if self.vault_locked.load(Ordering::Relaxed) {
            return false;
        }
        let session = Session::Cookie(Zeroizing::new(merged));
        if let Err(e) = self.save_session(&session) {
            tracing::warn!("cofre: rotação de cookies não gravada: {e}");
            return false;
        }
        inner.session = Some(session);
        inner.client = None;
        true
    }

    pub fn logout(&self) -> Result<(), AppError> {
        let mut inner = self.lock();
        // A sessão some antes do arquivo. A geração muda sob o mesmo lock,
        // então rotações antigas não conseguem recriar o cofre.
        self.clear_session_locked(&mut inner);
        self.pin_removal.store(false, Ordering::Relaxed);
        let result = self
            .vault
            .clear()
            .map_err(|e| AppError::new("vault", e.to_string()));
        drop(inner);
        result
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
        if let Some(hit) = self.search_cache_hit(&key) {
            return Ok(hit);
        }
        // SYN-09: uma busca idêntica em voo é compartilhada; a segunda chamada
        // espera o resultado da primeira em vez de repetir os POSTs.
        let lock = self.search_lock(&key);
        let _guard = lock.lock().await;
        if let Some(hit) = self.search_cache_hit(&key) {
            return Ok(hit);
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

    fn search_cache_hit(&self, key: &str) -> Option<SearchResult> {
        let mut inner = self.lock();
        let pos = inner
            .search_cache
            .iter()
            .position(|(k, at, _)| k == key && at.elapsed() < SEARCH_CACHE_TTL)?;
        let hit = inner.search_cache.remove(pos)?;
        let result = hit.2.clone();
        inner.search_cache.push_back(hit);
        Some(result)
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
    fn counts_use_cached_pages_without_network() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None, false).unwrap();
        {
            let mut inner = ytm.lock();
            inner.synced_playlists = Some(7);
            inner.synced_likes = Some(42);
        }
        let mut acc = Account::default();
        ytm.fill_counts(&mut acc);
        assert_eq!(acc.synced_playlists, 7);
        assert_eq!(acc.synced_likes, 42);
    }

    #[test]
    fn page_cache_discards_writes_from_old_generation() {
        let cache = PageCache::default();
        let epoch = cache.epoch();
        cache.set_home(epoch, HomeData::default());
        assert!(cache.home().is_some());
        cache.clear();
        assert!(cache.home().is_none());
        cache.set_home(epoch, HomeData::default());
        assert!(cache.home().is_none());
    }

    #[test]
    fn page_cache_discards_stale_playlist_invalidation() {
        let cache = PageCache::default();
        let epoch = cache.epoch();
        let pl1_epoch = cache.playlist_epoch("PL1");
        let pl2_epoch = cache.playlist_epoch("PL2");
        cache.invalidate_playlist("PL1");

        cache.set_playlist(
            epoch,
            pl1_epoch,
            "PL1",
            "PL1|".into(),
            PlaylistData::default(),
        );
        assert!(cache.playlist("PL1|").is_none());

        let current = cache.playlist_epoch("PL1");
        cache.set_playlist(
            epoch,
            current,
            "PL1",
            "PL1|".into(),
            PlaylistData::default(),
        );
        cache.set_playlist(
            epoch,
            pl2_epoch,
            "PL2",
            "PL2|".into(),
            PlaylistData::default(),
        );
        assert!(cache.playlist("PL1|").is_some());
        assert!(cache.playlist("PL2|").is_some());
    }

    #[test]
    fn global_clear_beats_current_playlist_epoch() {
        let cache = PageCache::default();
        let epoch = cache.epoch();
        let playlist_epoch = cache.playlist_epoch("PL1");
        cache.clear();
        cache.set_playlist(
            epoch,
            playlist_epoch,
            "PL1",
            "PL1|".into(),
            PlaylistData::default(),
        );
        assert!(cache.playlist("PL1|").is_none());
    }

    #[test]
    fn session_change_clears_pending_added() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None, false).unwrap();
        let mut inner = ytm.lock();
        inner
            .added
            .insert("PL1".into(), vec![(Track::default(), Instant::now())]);
        ytm.bump_session_locked(&mut inner);
        assert!(inner.added.is_empty());
    }

    #[test]
    fn no_session_reports_reason() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None, false).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let st = rt.block_on(ytm.account_status());
        assert!(!st.is_connected);
        assert_eq!(st.reason, "no-session");
        assert!(!ytm.has_cookie());
    }

    #[cfg(windows)]
    #[test]
    fn pin_vault_stays_locked_until_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let key = [5u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, true).unwrap();
        assert!(ytm.is_vault_locked());
        assert!(!ytm.has_cookie());
        let generation = ytm.session_generation();
        assert!(ytm
            .save_cookie(Zeroizing::new("SAPISID=novo".to_owned()), generation)
            .is_err());
        assert!(ytm.unlock_vault(&[9u8; 32]).is_err());
        assert!(!ytm.has_cookie());
        ytm.unlock_vault(&key).unwrap();
        assert!(!ytm.is_vault_locked());
        assert_eq!(ytm.session().unwrap().cookie(), Some("SAPISID=abc; SID=1"));
        assert_eq!(vault.kind().unwrap(), VaultKind::PinProtected);
        ytm.lock_vault();
        assert!(ytm.is_vault_locked());
        assert!(!ytm.has_cookie());
        ytm.unlock_vault(&key).unwrap();
        assert!(ytm.has_cookie());
        ytm.logout().unwrap();
        assert!(!vault.exists());
    }

    #[cfg(windows)]
    #[test]
    fn logout_keeps_key_for_next_login() {
        let dir = tempfile::tempdir().unwrap();
        let key = [7u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, true).unwrap();
        ytm.unlock_vault(&key).unwrap();
        ytm.logout().unwrap();
        assert!(!vault.exists());
        assert!(!ytm.has_cookie());
        let generation = ytm.session_generation();
        ytm.save_cookie(Zeroizing::new("SAPISID=novo; SID=2".to_owned()), generation)
            .unwrap();
        assert_eq!(vault.kind().unwrap(), VaultKind::PinProtected);
        assert!(ytm.has_cookie());
    }

    #[cfg(windows)]
    #[test]
    fn reset_after_full_purge_allows_new_login() {
        let dir = tempfile::tempdir().unwrap();
        let key = [3u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, true).unwrap();
        ytm.unlock_vault(&key).unwrap();
        ytm.logout().unwrap();
        // Sequência da purga completa: Lock::wipe + reset do estado do Ytm.
        ytm.reset_vault_state();
        assert!(!ytm.is_vault_locked());
        assert!(!ytm.has_cookie());
        let generation = ytm.session_generation();
        ytm.save_cookie(Zeroizing::new("SAPISID=novo; SID=2".to_owned()), generation)
            .unwrap();
        assert!(ytm.has_cookie());
        assert!(vault.exists());
    }

    #[cfg(windows)]
    #[test]
    fn pin_removal_blocks_vault_writes_until_finished() {
        let dir = tempfile::tempdir().unwrap();
        let key = [4u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, true).unwrap();
        ytm.unlock_vault(&key).unwrap();
        let (cookie, generation) = ytm.session_cookie_with_generation().unwrap();
        let generation_now = ytm.session_generation();

        assert!(ytm.begin_pin_removal());
        assert!(!ytm.begin_pin_removal(), "remoção já em andamento");
        assert!(!ytm.save_rotated_cookie(&cookie, generation, "SAPISID=rot; SID=2".into()));
        assert!(ytm
            .save_cookie(
                Zeroizing::new("SAPISID=novo; SID=2".to_owned()),
                generation_now
            )
            .is_err());
        assert_eq!(ytm.session().unwrap().cookie(), Some("SAPISID=abc; SID=1"));

        ytm.end_pin_removal(false);
        assert!(ytm.save_rotated_cookie(&cookie, generation, "SAPISID=rot; SID=2".into()));
        assert_eq!(vault.kind().unwrap(), VaultKind::PinProtected);
    }

    #[cfg(windows)]
    #[test]
    fn stale_generation_cannot_recreate_vault() {
        let dir = tempfile::tempdir().unwrap();
        let key = [8u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, true).unwrap();
        ytm.unlock_vault(&key).unwrap();
        let (old_cookie, old_generation) = ytm.session_cookie_with_generation().unwrap();
        ytm.logout().unwrap();
        assert!(!vault.exists());
        assert!(!ytm.save_rotated_cookie(&old_cookie, old_generation, "SAPISID=rot; SID=2".into()));
        assert!(ytm
            .save_cookie(
                Zeroizing::new("SAPISID=antigo; SID=1".to_owned()),
                old_generation
            )
            .is_err());
        assert!(!vault.exists());

        let generation = ytm.session_generation();
        assert!(ytm
            .save_cookie(
                Zeroizing::new("SAPISID=antigo; SID=1".to_owned()),
                generation
            )
            .is_ok());
        ytm.lock_vault();
        assert!(ytm
            .save_cookie(
                Zeroizing::new("SAPISID=novo; SID=2".to_owned()),
                ytm.session_generation()
            )
            .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn logout_races_rotation_without_resurrecting_vault() {
        let dir = tempfile::tempdir().unwrap();
        let key = [9u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save_with_key(&Session::from_cookie("SAPISID=abc; SID=1"), &key)
            .unwrap();
        let ytm = Arc::new(Ytm::open(dir.path(), None, true).unwrap());
        ytm.unlock_vault(&key).unwrap();
        let (cookie, generation) = ytm.session_cookie_with_generation().unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(2));

        let worker = {
            let ytm = Arc::clone(&ytm);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                ytm.save_rotated_cookie(&cookie, generation, "SAPISID=rot; SID=2".into())
            })
        };
        barrier.wait();
        ytm.logout().unwrap();
        let _ = worker.join().unwrap();
        assert!(!vault.exists(), "logout venceu a rotação");
        assert!(!ytm.has_cookie());
        assert!(!ytm.save_rotated_cookie(
            "SAPISID=rot; SID=2",
            generation,
            "SAPISID=velho; SID=1".into()
        ));
    }

    #[cfg(windows)]
    #[test]
    fn adopt_key_migrates_legacy_vault() {
        let dir = tempfile::tempdir().unwrap();
        let key = [6u8; 32];
        let vault = Vault::new(dir.path());
        vault
            .save(&Session::from_cookie("SAPISID=abc; SID=1"))
            .unwrap();
        let ytm = Ytm::open(dir.path(), None, false).unwrap();
        ytm.adopt_vault_key(&key).unwrap();
        assert_eq!(vault.kind().unwrap(), VaultKind::PinProtected);
        assert_eq!(ytm.session().unwrap().cookie(), Some("SAPISID=abc; SID=1"));
        ytm.downgrade_vault_to_legacy(&key).unwrap();
        assert_eq!(vault.kind().unwrap(), VaultKind::Legacy);
    }

    #[test]
    fn revoked_marks_session_without_erasing_it() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None, false).unwrap();
        ytm.set_session(Some(Session::Cookie(Zeroizing::new(
            "SAPISID=a; SID=b".to_owned(),
        ))));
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
