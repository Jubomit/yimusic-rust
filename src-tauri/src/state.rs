use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use yimusic_core::security::Lock;
use yimusic_core::service::Ytm;
use yimusic_core::storage::Store;

pub struct AppState {
    pub store: Arc<Store>,
    pub ytm: Arc<Ytm>,
    pub rate: yimusic_core::rate::RateLimiter,
    pub security: std::sync::Mutex<Lock>,
    pub maximized: AtomicBool,
}
