mod artist;
mod downloads;
mod explore;
mod history;
mod home;
mod library;
mod liked;
mod local;
mod playlist;
mod search;
mod settings;
mod youtube;

use dioxus::prelude::*;

use crate::state::{Nav, Player, Tab};

pub use library::is_system_playlist;

#[component]
pub fn ActiveView(tab: Tab) -> Element {
    let nav = use_context::<Nav>();
    let connected = *use_context::<Player>().connected.read();
    match tab {
        Tab::Home if !connected => rsx! { home::LocalHome {} },
        Tab::Home => rsx! { home::HomeView {} },
        Tab::Explore => rsx! { explore::ExploreView {} },
        Tab::Local => rsx! { local::LocalView {} },
        Tab::LocalPlaylist => rsx! { local::PlaylistView {} },
        Tab::YouTube => rsx! { youtube::YouTubeView {} },
        Tab::Stored => rsx! { crate::components::contained::StoredView {} },
        Tab::Search => rsx! { search::SearchView {} },
        Tab::Library => rsx! { library::LibraryView {} },
        Tab::Liked => rsx! { liked::LikedView {} },
        Tab::History => rsx! { history::HistoryView {} },
        Tab::Downloads => rsx! { downloads::DownloadsView {} },
        Tab::PlaylistDetail if nav.playlist.read().is_some() => {
            let pl = nav.playlist.read().clone().unwrap_or_default();
            rsx! { playlist::PlaylistDetailView { playlist: pl } }
        }
        Tab::ArtistDetail if nav.artist.read().is_some() => {
            let a = nav.artist.read().clone().unwrap_or_default();
            rsx! { artist::ArtistView { artist: a } }
        }
        Tab::PlaylistDetail | Tab::ArtistDetail => rsx! { home::HomeView {} },
        Tab::Settings => rsx! { settings::SettingsView {} },
    }
}
