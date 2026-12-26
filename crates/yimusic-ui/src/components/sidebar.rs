use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{containment, LibraryData};

use crate::cache::use_ytm;
use crate::components::shared::{CoverImage, YtMusicMark};
use crate::dom;
use crate::downloads::Downloads;
use crate::icons::{self, Icon};
use crate::playlists::Playlists;
use crate::state::{Nav, NewPlaylistIn, Tab};
use crate::userdata::UserData;
use crate::views::is_system_playlist;

#[component]
fn NavItem(
    tab: Tab,
    label: &'static str,
    title: &'static str,
    svg: &'static str,
    children: Element,
) -> Element {
    let mut nav = use_context::<Nav>();
    let current = *nav.tab.read();
    let active = current == tab;
    rsx! {
        button {
            class: if active { "nav-item active" } else { "nav-item" },
            title: "{title}",
            onclick: move |_| nav.tab.set(tab),
            Icon { svg, size: 20, class: "nav-icon" }
            span { "{label}" }
            {children}
        }
    }
}

#[component]
pub fn Sidebar() -> Element {
    let mut nav = use_context::<Nav>();
    let data = use_context::<UserData>();
    let connected = *data.connected.read();
    let downloads = use_context::<Downloads>();
    let has_downloads = (connected && containment::YOUTUBE_DOWNLOADS_ENABLED)
        || *downloads.downloaded_count.read() > 0;
    let collapsed = *nav.sidebar_collapsed.read();
    let likes_badge = if connected && *data.likes_loading.read() {
        "–".to_owned()
    } else {
        data.liked.read().len().to_string()
    };
    let q = use_ytm::<LibraryData>(
        (connected).then(|| "library".into()),
        "ytm_library",
        json!({}),
    );
    let reload = q.reload;
    let playlists: Vec<_> = q
        .data
        .as_ref()
        .map(|d| {
            d.playlists
                .iter()
                .filter(|p| {
                    p.kind == "playlist" && !is_system_playlist(&p.id) && !data.is_private(&p.id)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let open_id = (*nav.tab.read() == Tab::PlaylistDetail)
        .then(|| nav.playlist.read().as_ref().map(|p| p.id.clone()))
        .flatten();

    rsx! {
        aside { class: if collapsed { "sidebar collapsed" } else { "sidebar" },
            button {
                r#type: "button",
                class: "icon-btn sidebar-collapse-btn",
                "aria-label": if collapsed { "Expandir menu lateral" } else { "Recolher menu lateral" },
                "aria-expanded": "{!collapsed}",
                title: if collapsed { "Expandir menu (Ctrl+B)" } else { "Recolher menu (Ctrl+B)" },
                onclick: move |_| nav.toggle_sidebar(),
                Icon { svg: if collapsed { icons::PANEL_LEFT_OPEN } else { icons::PANEL_LEFT_CLOSE }, size: 20 }
            }
            nav { class: "nav-group",
                if !connected {
                    NavItem { tab: Tab::Home, label: "Início", title: "Início", svg: icons::HOME }
                    NavItem { tab: Tab::YouTube, label: "YouTube", title: "YouTube", svg: icons::COMPASS }
                    NavItem { tab: Tab::Library, label: "Biblioteca", title: "Biblioteca", svg: icons::LIBRARY }
                } else {
                    NavItem { tab: Tab::Home, label: "Início", title: "Início", svg: icons::HOME }
                    NavItem { tab: Tab::Explore, label: "Explorar", title: "Explorar", svg: icons::COMPASS }
                    NavItem { tab: Tab::Library, label: "Biblioteca", title: "Biblioteca", svg: icons::LIBRARY }
                }
                NavItem { tab: Tab::Liked, label: "Curtidas", title: "Músicas Curtidas", svg: icons::HEART,
                    if connected {
                        span { class: "nav-badge", "{likes_badge}" }
                    }
                }
                NavItem { tab: Tab::History, label: "Histórico", title: "Histórico", svg: icons::HISTORY }
                if has_downloads {
                    NavItem { tab: Tab::Downloads, label: "Downloads", title: "Downloads Offline", svg: icons::DOWNLOAD_CLOUD }
                }
            }
            div { class: "sidebar-playlists custom-scrollbar",
            LocalPlaylists {}
            if connected {
            div { class: "sidebar-section-header", title: "YouTube Music",
                YtMusicMark { size: 20 }
                span { "YouTube Music" }
                button {
                    r#type: "button",
                    class: "icon-btn",
                    id: "btn-new-account-playlist",
                    title: "Criar playlist no YouTube Music",
                    "aria-label": "Criar playlist no YouTube Music",
                    "aria-haspopup": "dialog",
                    onclick: move |_| nav.new_playlist.set(Some(NewPlaylistIn::Account)),
                    Icon { svg: icons::PLUS, size: 18 }
                }
            }
            div { class: "playlists-list",
                if q.loading {
                    p { class: "sidebar-empty-hint", role: "status", "Carregando playlists..." }
                }
                if q.error.is_some() {
                    p { class: "sidebar-empty-hint", role: "alert", "Não foi possível carregar suas playlists." }
                    button {
                        r#type: "button",
                        class: "btn section-more-btn",
                        id: "btn-retry-account-playlists",
                        title: "Carregar as playlists de novo",
                        onclick: move |_| reload.run(),
                        "Tentar de novo"
                    }
                }
                if q.data.is_some() && playlists.is_empty() {
                    p { class: "sidebar-empty-hint", "Nenhuma playlist ainda" }
                }
                for pl in playlists {
                    {
                        let (p1, p2) = (pl.clone(), pl.clone());
                        let active = open_id.as_deref() == Some(pl.id.as_str());
                        rsx! {
                            div {
                                key: "{pl.id}",
                                class: if active { "playlist-item active" } else { "playlist-item" },
                                role: "button",
                                tabindex: "0",
                                title: "{pl.title}",
                                onclick: move |_| nav.open_playlist(p1.clone()),
                                onkeydown: move |e| {
                                    if dom::press_key(&e) {
                                        nav.open_playlist(p2.clone());
                                    }
                                },
                                div { class: "playlist-thumb",
                                    CoverImage { src: pl.cover.clone(), alt: pl.title.clone(), class: "playlist-thumb-img" }
                                }
                                div { class: "playlist-info",
                                    span { class: "playlist-title", "{pl.title}" }
                                    span { class: "playlist-count", "{pl.subtitle}" }
                                }
                            }
                        }
                    }
                }
            }
            }
            }
            div { class: "sidebar-foot",
                NavItem { tab: Tab::Settings, label: "Ajustes", title: "Ajustes", svg: icons::SETTINGS }
            }
        }
    }
}

#[component]
fn LocalPlaylists() -> Element {
    let mut nav = use_context::<Nav>();
    let playlists = use_context::<Playlists>();
    let open = (*nav.tab.read() == Tab::LocalPlaylist).then(|| nav.local_playlist.read().clone());
    let list = playlists.list.read().clone();
    rsx! {
        div { class: "sidebar-section-header", title: "Neste computador",
            Icon { svg: icons::MONITOR, size: 20 }
            span { "Computador" }
            button {
                r#type: "button",
                class: "icon-btn",
                id: "btn-new-playlist",
                title: "Criar playlist neste computador",
                "aria-label": "Criar playlist neste computador",
                "aria-haspopup": "dialog",
                onclick: move |_| nav.new_playlist.set(Some(NewPlaylistIn::Computer)),
                Icon { svg: icons::PLUS, size: 18 }
            }
        }
        div { class: "playlists-list",
            for p in list {
                {
                    let id = p.id.clone();
                    let cover = p.tracks.iter().map(|t| t.cover.clone()).find(|c| !c.is_empty()).unwrap_or_default();
                    let active = open.as_deref() == Some(p.id.as_str());
                    rsx! {
                        button {
                            key: "{p.id}",
                            r#type: "button",
                            class: if active { "playlist-link active" } else { "playlist-link" },
                            title: "{p.name}",
                            onclick: move |_| {
                                nav.local_playlist.set(id.clone());
                                nav.tab.set(Tab::LocalPlaylist);
                            },
                            div { class: "playlist-thumb",
                                CoverImage { src: cover, alt: "", class: "playlist-thumb-img" }
                            }
                            span { class: "playlist-title", "{p.name}" }
                        }
                    }
                }
            }
        }
    }
}
