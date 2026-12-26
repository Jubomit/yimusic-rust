use serde::{Deserialize, Serialize};

pub mod containment;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExistingTrack {
    pub set_video_id: String,
    pub video_id: String,
    pub cover: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub offline: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub needs_cookie: bool,
    #[serde(default)]
    pub duplicate: bool,
    #[serde(default)]
    pub version: bool,
    #[serde(default)]
    pub existing_title: String,
    #[serde(default)]
    pub existing_track: Option<Box<ExistingTrack>>,
    #[serde(default)]
    pub signed_out: bool,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn invalid() -> Self {
        Self::new("invalid", "Parâmetro inválido.")
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub name: String,
    #[serde(default)]
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub kind: String,
    pub album: String,
    pub duration: f64,
    pub cover: String,
    pub color: String,
    #[serde(alias = "secondaryColor")]
    pub secondary_color: String,
    pub genre: String,
    pub plays: String,
    pub copies: Option<u32>,
    #[serde(alias = "setVideoIds")]
    pub set_video_ids: Vec<String>,
    #[serde(alias = "addedAt")]
    pub added_at: Option<f64>,
}

impl Track {
    pub fn empty() -> Self {
        Self {
            title: "Nada tocando".into(),
            artist: "Escolha uma música".into(),
            color: "#ff0033".into(),
            secondary_color: "#7928ca".into(),
            ..Self::default()
        }
    }
}

pub const PLAYLIST_PENDING_TTL_MS: u64 = 120_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AddOutcome {
    pub set_video_id: String,
    pub listed_video_id: String,
    pub listed_as: Option<Track>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistCard {
    pub id: String,
    pub kind: String,
    #[serde(alias = "browseId")]
    pub browse_id: String,
    pub title: String,
    pub subtitle: String,
    pub cover: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistCard {
    pub name: String,
    pub id: String,
    pub cover: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchResult {
    pub tracks: Vec<Track>,
    pub playlists: Vec<PlaylistCard>,
    pub videos: Vec<Track>,
    pub artists: Vec<ArtistCard>,
    pub corrected_query: String,
    pub from_link: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    pub title: String,
    pub tracks: Vec<Track>,
    pub playlists: Vec<PlaylistCard>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeData {
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryData {
    pub playlists: Vec<PlaylistCard>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistData {
    pub id: String,
    pub name: String,
    pub description: String,
    pub cover: String,
    pub tracks: Vec<Track>,
    pub duplicates: u32,
    pub editable: bool,
    pub complete: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistData {
    pub id: String,
    pub name: String,
    pub description: String,
    pub cover: String,
    pub tracks: Vec<Track>,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelatedData {
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsData {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub is_connected: bool,
    pub name: String,
    pub email: String,
    pub avatar: String,
    pub is_premium: Option<bool>,
    pub channel_id: String,
    pub synced_playlists: u32,
    pub synced_likes: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountStatus {
    pub is_connected: bool,
    pub reason: String,
    pub message: String,
    pub account: Option<Account>,
    pub renewed: bool,
}

pub const THEMES: [&str; 5] = ["dark", "light", "auto", "oled", "sunset"];
pub const DEFAULT_THEME: &str = "auto";

pub mod store_keys {
    pub const PREFS: &str = "prefs";
    pub const SESSION: &str = "session";
    pub const LIKED: &str = "liked";
    pub const HISTORY: &str = "history";
    pub const ACCOUNT: &str = "account";
    pub const THEME: &str = "theme";
    pub const SEARCH_HISTORY: &str = "search_history";
    pub const LYRICS_OFFSETS: &str = "lyrics_offsets";
    pub const PRIVATE_PLAYLISTS: &str = "private_playlists";
    pub const SAVED_PLAYLISTS: &str = "saved_playlists";
    pub const DESKTOP_PREFS: &str = "desktop_prefs";
    pub const DOWNLOADS_QUOTA_GB: &str = "downloads_quota_gb";
    pub const AUTO_DOWNLOAD: &str = "auto_download";
    pub const DEV_ERROR_SOUND: &str = "dev_error_sound";
    pub const YOUTUBE_LINKS: &str = "youtube_links";
    pub const LOCAL_PLAYLISTS: &str = "local_playlists";

    pub const ALL: [&str; 16] = [
        PREFS,
        SESSION,
        LIKED,
        HISTORY,
        ACCOUNT,
        THEME,
        SEARCH_HISTORY,
        LYRICS_OFFSETS,
        PRIVATE_PLAYLISTS,
        SAVED_PLAYLISTS,
        DESKTOP_PREFS,
        DOWNLOADS_QUOTA_GB,
        AUTO_DOWNLOAD,
        DEV_ERROR_SOUND,
        YOUTUBE_LINKS,
        LOCAL_PLAYLISTS,
    ];
}

pub mod events {
    pub const WINDOW_MAXIMIZED: &str = "window:maximized";
    pub const WINDOW_HIDDEN: &str = "window:hidden";
    pub const LOCAL_CHANGED: &str = "local:changed";
    pub const LOCAL_PROGRESS: &str = "local:progress";
    pub const PLAYER_ADVANCED: &str = "player:advanced";
    pub const PLAYER_SLEPT: &str = "player:slept";
    pub const PLAYER_ACCOUNT: &str = "player:account";
    /// O sync em segundo plano aplicou um bundle no store; a UI deve reler.
    pub const SYNC_CHANGED: &str = "sync:changed";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreSetArgs<V> {
    pub key: String,
    pub value: V,
}

pub fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub const LOCAL_PREFIX: &str = "local-";

pub fn is_local_id(id: &str) -> bool {
    id.strip_prefix(LOCAL_PREFIX)
        .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

pub fn is_track_id(id: &str) -> bool {
    is_video_id(id) || is_local_id(id)
}

/// Valida um ID de canal do YouTube (`UC` + 22 caracteres URL-safe).
pub fn is_channel_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id[2..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn is_cookie_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.!#$%&'*+^`|~-".contains(&b))
}

pub fn is_cookie_value(value: &str) -> bool {
    value.len() <= 4096
        && value
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
}

pub fn is_rotating_cookie_name(name: &str) -> bool {
    matches!(
        name,
        "__Secure-1PSIDTS" | "__Secure-3PSIDTS" | "__Secure-1PSIDCC" | "__Secure-3PSIDCC" | "SIDCC"
    )
}

pub fn apply_rotated_cookies(cookie: &str, rotated: &[(String, String)]) -> Option<String> {
    let mut pairs = parse_cookie_string(cookie);
    if pairs.is_empty() {
        return None;
    }
    let mut changed = false;
    for (name, value) in rotated {
        if !is_rotating_cookie_name(name) || value.is_empty() || !is_cookie_value(value) {
            continue;
        }
        match pairs.iter().position(|(n, _)| n == name) {
            Some(i) if pairs[i].1 != *value => {
                pairs[i].1 = value.clone();
                changed = true;
            }
            Some(_) => {}
            None if pairs.len() < 80 => {
                pairs.push((name.clone(), value.clone()));
                changed = true;
            }
            None => {}
        }
    }
    changed.then(|| {
        pairs
            .iter()
            .map(|(n, v)| format!("{n}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    })
}

pub fn parse_cookie_string(cookie: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in cookie.split(';').map(str::trim_start) {
        let Some(eq) = part.find('=').filter(|e| *e > 0) else {
            continue;
        };
        let (name, value) = (&part[..eq], &part[eq + 1..]);
        if !is_cookie_name(name) || !is_cookie_value(value) {
            continue;
        }
        out.push((name.to_owned(), value.to_owned()));
        if out.len() >= 80 {
            break;
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncUser {
    pub id: i64,
    pub google_sub: String,
    pub email: String,
    pub name: String,
    pub avatar: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncStatus {
    pub connected: bool,
    pub server_url: String,
    pub user: Option<SyncUser>,
    pub last_sync_at: Option<f64>,
    pub last_attempt_at: Option<f64>,
    pub last_error: Option<String>,
    pub pending_changes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncOutcome {
    pub synced: bool,
    pub changed_keys: Vec<String>,
    pub status: SyncStatus,
}

pub const SYNC_STATE_KEYS: [&str; 8] = [
    store_keys::LIKED,
    store_keys::PRIVATE_PLAYLISTS,
    store_keys::SAVED_PLAYLISTS,
    store_keys::HISTORY,
    store_keys::SEARCH_HISTORY,
    store_keys::PREFS,
    store_keys::LYRICS_OFFSETS,
    store_keys::THEME,
];

pub fn is_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    matches!(bytes.len(), 4 | 7 | 9)
        && bytes[0] == b'#'
        && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}

pub fn safe_file_stem(title: &str, fallback: &str) -> String {
    fn reserved(stem: &str) -> bool {
        let base = stem.split('.').next().unwrap_or("").trim_end_matches(' ');
        let upper = base.to_ascii_uppercase();
        matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || upper
                .strip_prefix("COM")
                .or_else(|| upper.strip_prefix("LPT"))
                .is_some_and(|n| {
                    let mut chars = n.chars();
                    matches!((chars.next(), chars.next()), (Some(c), None) if ('1'..='9').contains(&c))
                })
    }
    let sanitize = |raw: &str| -> Option<String> {
        let clean: String = raw
            .chars()
            .map(|c| {
                if "\\/:*?\"<>|".contains(c) || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let stem: String = clean.trim().chars().take(80).collect();
        let stem = stem.trim_end_matches([' ', '.']).to_owned();
        (!stem.is_empty() && !reserved(&stem)).then_some(stem)
    };
    sanitize(title)
        .or_else(|| sanitize(fallback))
        .unwrap_or_else(|| "yimusic".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_accept_and_reject_ids_and_cookies() {
        assert!(is_video_id("mrTQ0Buu2Us"));
        assert!(!is_video_id("mrTQ0Buu2U"));
        assert!(!is_video_id("mrTQ0Buu2U/"));
        assert!(is_channel_id("UCaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!is_channel_id("UCaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!is_channel_id("MPREb_aaaaaaaaaaaaaaaaaaa"));

        let parsed =
            parse_cookie_string("SID=abc; bad name=x; HSID=1; X=a;Path=/; Y=\"q\"; =v; Z=ok");
        assert_eq!(
            parsed,
            vec![
                ("SID".into(), "abc".into()),
                ("HSID".into(), "1".into()),
                ("X".into(), "a".into()),
                ("Path".into(), "/".into()),
                ("Z".into(), "ok".into()),
            ]
        );
    }

    #[test]
    fn safe_export_names() {
        assert_eq!(safe_file_stem("A/B:C?", "fallback"), "A B C");
        assert_eq!(safe_file_stem("  nome... ", "fallback"), "nome");
        assert_eq!(safe_file_stem("CON", "id"), "id");
        assert_eq!(safe_file_stem("aux.txt", "id"), "id");
        assert_eq!(safe_file_stem("COM9.lrc", "id"), "id");
        assert_eq!(safe_file_stem("lpt10", "id"), "lpt10");
        assert_eq!(safe_file_stem("", "a/b:c"), "a b c");
        assert_eq!(safe_file_stem("CON", "NUL"), "yimusic");
        assert_eq!(safe_file_stem("", ""), "yimusic");
    }

    #[test]
    fn hex_color_rule_is_single() {
        for ok in ["#abc", "#A1B2C3", "#a1b2c3d4"] {
            assert!(is_hex_color(ok), "{ok}");
        }
        for bad in ["", "#", "abc", "#abcd", "#ggg", "#123456;x", "#ççç", "red"] {
            assert!(!is_hex_color(bad), "{bad}");
        }
    }
}
