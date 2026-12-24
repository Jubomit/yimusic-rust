use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use yimusic_types::{ArtistRef, PlaylistCard, Track};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Explore,
    Library,
    Liked,
    Search,
    LocalPlaylist,
    YouTube,
    Stored,
    History,
    Downloads,
    Settings,
    PlaylistDetail,
    ArtistDetail,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryFilter {
    All,
    YouTube,
    Computer,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewPlaylistIn {
    Account,
    Computer,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
            Repeat::Off => Repeat::All,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Nav {
    pub tab: Signal<Tab>,
    pub mood: Signal<String>,
    pub search: Signal<String>,
    pub sidebar_collapsed: Signal<bool>,
    pub show_shortcuts: Signal<bool>,
    pub new_playlist: Signal<Option<NewPlaylistIn>>,
    pub library_filter: Signal<LibraryFilter>,
    pub playlist: Signal<Option<PlaylistCard>>,
    pub playlist_highlight: Signal<Option<String>>,
    pub artist: Signal<Option<ArtistRef>>,
    pub local_playlist: Signal<String>,
    pub artist_return: Signal<Option<(Tab, Option<PlaylistCard>)>>,
}

const SIDEBAR_KEY: &str = "yimusic_sidebar";
const SIDEBAR_COLLAPSED: &str = "collapsed";

pub fn sidebar_starts_collapsed() -> bool {
    let narrow = web_sys::window()
        .and_then(|w| w.match_media("(max-width: 900px)").ok().flatten())
        .is_some_and(|m| m.matches());
    narrow
        || crate::theme::local_storage()
            .and_then(|s| s.get_item(SIDEBAR_KEY).ok().flatten())
            .is_some_and(|v| v == SIDEBAR_COLLAPSED)
}

impl Nav {
    pub fn toggle_sidebar(mut self) {
        let collapsed = !*self.sidebar_collapsed.peek();
        self.sidebar_collapsed.set(collapsed);
        if let Some(storage) = crate::theme::local_storage() {
            let value = if collapsed { SIDEBAR_COLLAPSED } else { "open" };
            let _ = storage.set_item(SIDEBAR_KEY, value);
        }
    }

    pub fn open_computer_library(mut self) {
        self.library_filter.set(LibraryFilter::Computer);
        self.tab.set(Tab::Library);
    }

    pub fn open_playlist(mut self, pl: PlaylistCard) {
        self.playlist_highlight.set(None);
        self.playlist.set(Some(pl));
        self.tab.set(Tab::PlaylistDetail);
    }

    pub fn open_playlist_highlight(mut self, pl: PlaylistCard, set_video_id: String) {
        let playlist_id = pl.id.clone();
        self.open_playlist(pl);
        if set_video_id.is_empty() {
            return;
        }
        self.playlist_highlight.set(Some(set_video_id.clone()));
        spawn_forever(async move {
            crate::dom::sleep_ms(2_000).await;
            let current_playlist = self.playlist.read().as_ref().map(|p| p.id.clone());
            let current = self.playlist_highlight.read().clone();
            if current_playlist.as_deref() == Some(playlist_id.as_str())
                && current.as_deref() == Some(set_video_id.as_str())
            {
                self.playlist_highlight.set(None);
            }
        });
    }

    pub fn open_artist(mut self, artist: &ArtistRef) {
        if artist.id.is_empty() {
            return;
        }
        self.playlist_highlight.set(None);
        let tab = *self.tab.peek();
        if tab != Tab::ArtistDetail {
            let pl = self.playlist.peek().clone();
            self.artist_return.set(Some((tab, pl)));
        }
        self.artist.set(Some(artist.clone()));
        self.tab.set(Tab::ArtistDetail);
    }
}

#[derive(Clone, Copy)]
pub struct Player {
    pub current: Signal<Track>,
    pub playing: Signal<bool>,
    pub current_time: Signal<f64>,
    pub duration: Signal<f64>,
    pub volume: Signal<f64>,
    pub muted: Signal<bool>,
    pub repeat: Signal<Repeat>,
    pub shuffle: Signal<bool>,
    pub rate: Signal<f64>,
    pub auto_radio: Signal<bool>,
    pub normalize: Signal<bool>,
    pub compressor: Signal<bool>,
    pub history_enabled: Signal<bool>,
    pub eq: Signal<crate::eq::EqState>,
    pub sleep_timer: Signal<Option<crate::eq::SleepTimer>>,
    pub lyrics: Signal<crate::lyrics::LyricsState>,
    pub lyrics_font: Signal<f64>,
    pub cover_spin: Signal<bool>,
    pub lyric_offsets: Signal<Vec<(String, f64)>>,
    pub keep_pitch: Signal<bool>,
    pub gapless: Signal<bool>,
    pub skip_silence: Signal<bool>,
    pub crossfade: Signal<f64>,
    pub blend: Signal<String>,
    pub device: Signal<String>,
    pub hidden: Signal<bool>,
    pub video_open: Signal<bool>,
    pub links: crate::youtube::Links,
    pub buffering: Signal<bool>,
    pub ad: Signal<bool>,
    pub skippable: Signal<bool>,
    pub queue: Signal<Vec<Track>>,
    pub index: Signal<usize>,
    pub spectrum: Signal<Vec<u8>>,
    pub connected: Signal<bool>,
    pub check: Signal<SessionCheck>,
    pub offline: Signal<std::collections::HashSet<String>>,
    pub show_lyrics: Signal<bool>,
    pub show_visualizer: Signal<bool>,
    pub show_equalizer: Signal<bool>,
    pub show_queue: Signal<bool>,
    pub direction: Signal<i8>,
    pub show_now_playing: Signal<bool>,
    pub mini: Signal<bool>,
    pub show_account_modal: Signal<bool>,
    pub(crate) refs: Signal<crate::engine::Refs>,
    pub(crate) data: crate::userdata::UserData,
    pub(crate) toasts: crate::toast::Toasts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionCheck {
    #[default]
    Pending,
    Confirmed,
    Expired,
    Refused,
}

impl SessionCheck {
    pub fn lost(self) -> bool {
        matches!(self, Self::Expired | Self::Refused)
    }

    pub fn verified(self) -> Self {
        if self == Self::Refused {
            self
        } else {
            Self::Confirmed
        }
    }
}

impl Player {
    pub fn new(data: crate::userdata::UserData, toasts: crate::toast::Toasts) -> Self {
        Self {
            current: Signal::new(Track::empty()),
            playing: Signal::new(false),
            current_time: Signal::new(0.0),
            duration: Signal::new(0.0),
            volume: Signal::new(0.8),
            muted: Signal::new(false),
            repeat: Signal::new(Repeat::All),
            shuffle: Signal::new(false),
            rate: Signal::new(1.0),
            auto_radio: Signal::new(true),
            normalize: Signal::new(true),
            compressor: Signal::new(false),
            history_enabled: Signal::new(true),
            eq: Signal::new(crate::eq::EqState::default()),
            sleep_timer: Signal::new(None),
            lyrics: Signal::new(crate::lyrics::LyricsState::default()),
            lyrics_font: Signal::new(34.0),
            cover_spin: Signal::new(true),
            lyric_offsets: Signal::new(Vec::new()),
            keep_pitch: Signal::new(true),
            gapless: Signal::new(true),
            skip_silence: Signal::new(false),
            crossfade: Signal::new(0.0),
            blend: Signal::new("linear".to_owned()),
            device: Signal::new(String::new()),
            hidden: Signal::new(false),
            video_open: Signal::new(false),
            links: crate::youtube::Links::new(),
            buffering: Signal::new(false),
            ad: Signal::new(false),
            skippable: Signal::new(false),
            queue: Signal::new(Vec::new()),
            index: Signal::new(0),
            spectrum: Signal::new(Vec::new()),
            connected: data.connected,
            check: Signal::new(SessionCheck::Pending),
            offline: Signal::new(std::collections::HashSet::new()),
            show_lyrics: Signal::new(false),
            show_visualizer: Signal::new(false),
            show_equalizer: Signal::new(false),
            show_queue: Signal::new(false),
            direction: Signal::new(1),
            show_now_playing: Signal::new(false),
            mini: Signal::new(false),
            show_account_modal: Signal::new(false),
            refs: Signal::new(crate::engine::Refs::default()),
            data,
            toasts,
        }
    }

    pub fn shown_volume(&self) -> f64 {
        if *self.muted.read() {
            0.0
        } else {
            *self.volume.read()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QueueResult {
    Ok,
    Current,
    Exists,
}

pub use yimusic_types::is_hex_color;

pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".into();
    }
    let total = secs.floor() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_login_or_player_clears_a_refused_session() {
        assert_eq!(SessionCheck::Pending.verified(), SessionCheck::Confirmed);
        assert_eq!(SessionCheck::Expired.verified(), SessionCheck::Confirmed);
        assert_eq!(SessionCheck::Refused.verified(), SessionCheck::Refused);
        assert!(SessionCheck::Expired.lost() && SessionCheck::Refused.lost());
        assert!(!SessionCheck::Pending.lost() && !SessionCheck::Confirmed.lost());
    }

    #[test]
    fn hex_colors_are_validated() {
        assert!(is_hex_color("#ff0033"));
        assert!(is_hex_color("#fff"));
        assert!(is_hex_color("#ff0033cc"));
        assert!(!is_hex_color(""));
        assert!(!is_hex_color("ff0033"));
        assert!(!is_hex_color("#gg0033"));
        assert!(!is_hex_color("#ff00"));
    }

    #[test]
    fn formats_like_the_react_app() {
        assert_eq!(format_time(f64::NAN), "0:00");
        assert_eq!(format_time(-1.0), "0:00");
        assert_eq!(format_time(5.9), "0:05");
        assert_eq!(format_time(65.0), "1:05");
        assert_eq!(format_time(3725.0), "1:02:05");
    }

    #[test]
    fn repeat_cycles_all_one_off() {
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
        assert_eq!(Repeat::Off.next(), Repeat::All);
    }
}
