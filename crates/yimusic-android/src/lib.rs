//! Ponte do app Android para o `yimusic-core`. Os dados voltam como JSON dos
//! mesmos tipos do desktop (`yimusic-types`), sem duplicar o contrato.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use yimusic_core::innertube::parse::{is_channel_id, is_video_id};
use yimusic_core::innertube::playlist_utils::is_set_video_id;
use yimusic_core::service::Ytm;
use yimusic_core::storage::Store;
use yimusic_types::AppError;

uniffi::setup_scaffolding!();

mod downloads;
pub use downloads::{OfflineFile, Progress, StreamPick};

#[cfg(target_os = "android")]
mod tls;

/// Cifra do Android Keystore, implementada em Kotlin.
#[uniffi::export(callback_interface)]
pub trait Keystore: Send + Sync {
    fn encrypt(&self, data: Vec<u8>) -> Option<Vec<u8>>;
    fn decrypt(&self, data: Vec<u8>) -> Option<Vec<u8>>;
}

/// Recebe o começo do Início (JSON) enquanto o resto ainda está chegando.
#[uniffi::export(callback_interface)]
pub trait HomeFirst: Send + Sync {
    fn show(&self, json: String);
}

#[cfg(not(windows))]
struct KeystoreProtector(Box<dyn Keystore>);

#[cfg(not(windows))]
impl yimusic_core::vault::Protector for KeystoreProtector {
    fn protect(&self, data: &[u8]) -> Option<Vec<u8>> {
        self.0.encrypt(data.to_vec())
    }
    fn unprotect(&self, data: &[u8]) -> Option<Vec<u8>> {
        self.0.decrypt(data.to_vec())
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("{reason}")]
    App { code: String, reason: String },
}

impl From<AppError> for CoreError {
    fn from(e: AppError) -> Self {
        Self::App {
            code: e.code,
            reason: e.message,
        }
    }
}

type Out = Result<String, CoreError>;

fn json<T: Serialize>(value: &T) -> Out {
    serde_json::to_string(value).map_err(|_| AppError::invalid().into())
}

fn check(ok: bool) -> Result<(), CoreError> {
    ok.then_some(()).ok_or_else(|| AppError::invalid().into())
}

fn browse_id(id: &str) -> Result<(), CoreError> {
    check(
        (2..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
    )
}

#[derive(uniffi::Object)]
pub struct Core {
    ytm: Ytm,
    store: Store,
    downloads: downloads::Downloads,
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new(data_dir: String, keystore: Box<dyn Keystore>) -> Result<Arc<Self>, CoreError> {
        #[cfg(not(windows))]
        yimusic_core::vault::set_protector(Box::new(KeystoreProtector(keystore)));
        #[cfg(windows)]
        drop(keystore);
        let dir = PathBuf::from(data_dir);
        Ok(Arc::new(Self {
            ytm: Ytm::open(&dir, None)?,
            store: Store::open(&dir),
            downloads: downloads::Downloads::open(&dir),
        }))
    }

    pub fn has_session(&self) -> bool {
        self.ytm.has_cookie()
    }

    pub fn logout(&self) -> Result<(), CoreError> {
        Ok(self.ytm.logout()?)
    }

    /// `{ tracks, totalBytes }` da biblioteca offline.
    pub fn downloads_list(&self) -> String {
        self.downloads.list().to_string()
    }

    /// Arquivo local da faixa, se baixada.
    pub fn download_file(&self, video_id: String) -> Option<OfflineFile> {
        is_video_id(&video_id)
            .then(|| self.downloads.file(&video_id))
            .flatten()
    }

    pub fn download_remove(&self, video_id: String) {
        if is_video_id(&video_id) {
            self.downloads.remove(&video_id);
        }
    }

    pub fn download_cancel(&self) {
        self.downloads.cancel();
    }

    /// Valor salvo (JSON) ou `null`.
    pub fn store_get(&self, key: String) -> String {
        self.store.get(&key).unwrap_or(Value::Null).to_string()
    }

    /// Grava com as mesmas chaves e limites do desktop.
    pub fn store_set(&self, key: String, value: String) -> Result<(), CoreError> {
        let value: Value = serde_json::from_str(&value).map_err(|_| AppError::invalid())?;
        self.store
            .set(&key, value)
            .map_err(|e| AppError::new("storage", e.to_string()))?;
        self.store
            .flush()
            .map_err(|e| AppError::new("storage", e.to_string()).into())
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Core {
    /// Valida o cookie no Google antes de gravar no cofre.
    pub async fn import_cookie(&self, cookie: String) -> Out {
        let cookie = zeroize::Zeroizing::new(cookie);
        let generation = self.ytm.session_generation();
        json(&self.ytm.import_cookie(&cookie, generation).await?)
    }

    pub async fn account_status(&self) -> Out {
        json(&self.ytm.account_status().await)
    }

    pub async fn search(&self, query: String) -> Out {
        json(&self.ytm.search(&query).await.map_err(AppError::from)?)
    }

    pub async fn home(&self, first: Box<dyn HomeFirst>) -> Out {
        let show = move |data| {
            if let Ok(text) = json(&data) {
                first.show(text);
            }
        };
        json(&self.ytm.home_with(show).await?)
    }

    pub async fn library(&self) -> Out {
        json(&self.ytm.library().await?)
    }

    pub async fn liked(&self) -> Out {
        json(&self.ytm.liked().await?)
    }

    pub async fn playlist(&self, id: String) -> Out {
        browse_id(&id)?;
        json(&self.ytm.playlist(&id).await?)
    }

    pub async fn album(&self, id: String) -> Out {
        browse_id(&id)?;
        json(&self.ytm.album(&id).await?)
    }

    pub async fn artist(&self, id: String) -> Out {
        check(is_channel_id(&id))?;
        json(&self.ytm.artist(&id).await?)
    }

    pub async fn related(&self, video_id: String) -> Out {
        check(is_video_id(&video_id))?;
        json(&self.ytm.related(&video_id).await?)
    }

    pub async fn like(&self, video_id: String, like: bool) -> Result<(), CoreError> {
        check(is_video_id(&video_id))?;
        Ok(self.ytm.like(&video_id, like).await?)
    }

    pub async fn playlist_add(
        &self,
        playlist_id: String,
        video_id: String,
        force: bool,
    ) -> Result<(), CoreError> {
        browse_id(&playlist_id)?;
        check(is_video_id(&video_id))?;
        self.ytm
            .playlist_add(&playlist_id, &video_id, None, force)
            .await?;
        Ok(())
    }

    pub async fn playlist_remove(
        &self,
        playlist_id: String,
        video_id: String,
        set_video_id: Option<String>,
    ) -> Result<(), CoreError> {
        browse_id(&playlist_id)?;
        check(is_video_id(&video_id))?;
        check(set_video_id.as_deref().is_none_or(is_set_video_id))?;
        self.ytm
            .playlist_remove(&playlist_id, &video_id, set_video_id.as_deref())
            .await?;
        Ok(())
    }

    /// Baixa o stream escolhido, com capa e letra.
    #[allow(clippy::too_many_arguments)]
    pub async fn download(
        &self,
        track_json: String,
        pick: StreamPick,
        user_agent: String,
        progress: Box<dyn Progress>,
    ) -> Result<(), CoreError> {
        let raw: Value = serde_json::from_str(&track_json).map_err(|_| AppError::invalid())?;
        let text = |key: &str| {
            raw.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let (id, title, artist, album) = (text("id"), text("title"), text("artist"), text("album"));
        check(is_video_id(&id))?;
        let lyrics = self
            .ytm
            .lyrics(&id, &title, &artist, &album, pick.duration, true)
            .await;
        let quota = self
            .store
            .get(yimusic_types::store_keys::DOWNLOADS_QUOTA_GB)
            .and_then(|v| v.as_u64())
            .filter(|gb| *gb > 0);
        Ok(self
            .downloads
            .download(
                &track_json,
                pick,
                &user_agent,
                quota,
                Some(lyrics),
                progress,
            )
            .await?)
    }

    pub async fn playlist_create(
        &self,
        title: String,
        video_ids: Vec<String>,
    ) -> Result<String, CoreError> {
        check(video_ids.iter().all(|id| is_video_id(id)))?;
        Ok(self.ytm.playlist_create(&title, &video_ids).await?)
    }

    pub async fn lyrics(
        &self,
        video_id: String,
        title: String,
        artist: String,
        album: String,
        duration: f64,
    ) -> Out {
        check(is_video_id(&video_id))?;
        // Faixa baixada: a letra salva vale mesmo sem internet.
        if let Some(saved) = self.downloads.lyrics(&video_id) {
            return json(&saved);
        }
        json(
            &self
                .ytm
                .lyrics(&video_id, &title, &artist, &album, duration, true)
                .await,
        )
    }
}
