use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn limit_for(command: &str) -> (usize, Duration) {
    let s = Duration::from_secs;
    match command {
        "ytm_search" => (15, s(10)),
        "ytm_home" | "ytm_library" | "ytm_liked" | "ytm_like" => (10, s(10)),
        "ytm_playlist_add" | "ytm_playlist_remove" => (10, s(10)),
        "ytm_playlist_create" => (5, s(60)),
        "ytm_playlist_replace" => (5, s(10)),
        "ytm_playlist_dedupe" => (3, s(60)),
        "ytm_playlist_update" => (10, s(60)),
        "ytm_playlist_delete" => (5, s(60)),
        "ytm_lyrics" | "ytm_cover_color" | "player_load" => (20, s(10)),
        "app_log_error" => (20, s(10)),
        "downloads_add" | "downloads_set_quota" | "downloads_export_lyrics" => (10, s(10)),
        "downloads_remove" | "downloads_cancel" | "downloads_clear" => (30, s(10)),
        "auth_get_account" | "open_external" => (10, s(10)),
        "auth_import_cookie" | "auth_logout" | "auth_panic_purge" | "auth_sync_library" => {
            (6, s(60))
        }
        "security_unlock"
        | "security_set_pin"
        | "security_remove_pin"
        | "security_set_auto_lock" => (5, s(60)),
        "sync_set_url"
        | "sync_login_google"
        | "sync_login_password"
        | "sync_register"
        | "sync_logout"
        | "sync_logout_all" => (6, s(60)),
        "sync_get_status" | "sync_cancel_login" => (20, s(10)),
        "sync_now" => (15, s(10)),
        "player_state" | "player_ready" => (20, s(1)),
        "player_spectrum" => (40, s(1)),
        "player_media_action" => (10, s(1)),
        c if c.starts_with("ytm_") => (40, s(10)),
        _ => (200, s(1)),
    }
}

#[derive(Default)]
pub struct RateLimiter {
    hits: Mutex<HashMap<&'static str, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn allow(&self, command: &'static str) -> bool {
        self.allow_at(command, Instant::now())
    }

    fn allow_at(&self, command: &'static str, now: Instant) -> bool {
        let (max, window) = limit_for(command);
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let q = hits.entry(command).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) > window) {
            q.pop_front();
        }
        if q.len() >= max {
            return false;
        }
        q.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_and_per_command() {
        let r = RateLimiter::default();
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(r.allow_at("ytm_playlist_dedupe", t0));
        }
        assert!(!r.allow_at("ytm_playlist_dedupe", t0));
        assert!(r.allow_at("ytm_search", t0));
        assert!(r.allow_at("ytm_playlist_dedupe", t0 + Duration::from_secs(61)));
        assert_eq!(limit_for("ytm_qualquer").0, 40);
        assert_eq!(limit_for("window_minimize").0, 200);
    }

    #[test]
    fn security_commands_have_strict_limits() {
        for command in [
            "security_unlock",
            "security_set_pin",
            "security_remove_pin",
            "security_set_auto_lock",
        ] {
            assert_eq!(
                limit_for(command),
                (5, Duration::from_secs(60)),
                "{command}"
            );
        }
        let r = RateLimiter::default();
        let t0 = Instant::now();
        for _ in 0..5 {
            assert!(r.allow_at("security_unlock", t0));
        }
        assert!(!r.allow_at("security_unlock", t0));
        assert!(r.allow_at("security_unlock", t0 + Duration::from_secs(61)));
    }
}
