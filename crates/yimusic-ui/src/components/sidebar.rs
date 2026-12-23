use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{containment, LibraryData};

use crate::cache::use_ytm;
use crate::components::shared::CoverImage;
use crate::dom;
use crate::icons::{self, Icon};
use crate::state::{Nav, Tab};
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
    let active = *nav.tab.read() == tab;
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
    let collapsed = *nav.sidebar_collapsed.read();
    let likes_badge = if !containment::LOCAL_ONLY && *data.likes_loading.read() {
        "–".to_owned()
    } else {
        data.liked.read().len().to_string()
    };
    let q = use_ytm::<LibraryData>(
        (!containment::LOCAL_ONLY).then(|| "library".into()),
        "ytm_library",
        json!({}),
    );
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
                title: if collapsed { "Expandir menu" } else { "Recolher menu" },
                onclick: move |_| nav.sidebar_collapsed.set(!collapsed),
                Icon { svg: if collapsed { icons::PANEL_LEFT_OPEN } else { icons::PANEL_LEFT_CLOSE }, size: 18 }
            }
            nav { class: "nav-group",
                if containment::LOCAL_ONLY {
                    NavItem { tab: Tab::Local, label: "Suas músicas", title: "Suas músicas", svg: icons::MUSIC }
                    NavItem { tab: Tab::YouTube, label: "YouTube", title: "YouTube", svg: icons::LINK2 }
                } else {
                    NavItem { tab: Tab::Home, label: "Início", title: "Início", svg: icons::HOME }
                    NavItem { tab: Tab::Explore, label: "Explorar", title: "Explorar", svg: icons::COMPASS }
                    NavItem { tab: Tab::Library, label: "Biblioteca", title: "Biblioteca", svg: icons::LIBRARY }
                }
                NavItem { tab: Tab::Liked, label: "Curtidas", title: "Músicas Curtidas", svg: icons::HEART,
                    span { class: "nav-badge", "{likes_badge}" }
                }
                NavItem { tab: Tab::History, label: "Histórico", title: "Histórico", svg: icons::HISTORY }
                if !containment::LOCAL_ONLY {
                    NavItem { tab: Tab::Downloads, label: "Downloads", title: "Downloads Offline", svg: icons::DOWNLOAD_CLOUD }
                }
                NavItem { tab: Tab::Settings, label: "Configurações", title: "Configurações", svg: icons::SETTINGS }
                if containment::LOCAL_ONLY {
                    NavItem { tab: Tab::Stored, label: "Dados antigos", title: "Dados antigos", svg: icons::SHIELD_CHECK }
                }
            }
            if !containment::LOCAL_ONLY {
            div { class: "sidebar-section-header", span { "Playlists" } }
            div { class: "playlists-list custom-scrollbar",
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
    }
}
