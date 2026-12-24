use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use yimusic_core::security::PrefsStore;
use yimusic_core::service::Ytm;
use yimusic_core::storage::Store;
use yimusic_core::sync::SyncClient;

pub struct AppState {
    pub store: Arc<Store>,
    pub ytm: Arc<Ytm>,
    pub sync: Arc<SyncClient>,
    pub rate: yimusic_core::rate::RateLimiter,
    pub security: std::sync::Mutex<PrefsStore>,
    pub maximized: AtomicBool,
    pub hidden: AtomicBool,
    /// Preserva a ordem dos `store_set`/`store_remove` quando eles saem da
    /// thread principal para o pool bloqueante.
    pub store_lock: tokio::sync::Mutex<()>,
}
