use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{LibraryData, Track};

use crate::cache::use_ytm;
use crate::components::shared::{
    AsyncState, CoverImage, EmptyState, MosaicCover, Origin, OriginBadge, PlaylistCardView,
    SearchField, YtMusicMark,
};
use crate::icons::{self, Icon};
use crate::local::Local;
use crate::playlists::{Playlist, Playlists};
use crate::state::{LibraryFilter, Nav, NewPlaylistIn, Player, Tab};
use crate::tracklist::{collate, normalize};
use crate::userdata::UserData;
use crate::views::local::{LocalSongs, MoreMenu};

pub fn is_system_playlist(id: &str) -> bool {
    matches!(id, "LM" | "SE")
}

fn count_label(n: usize) -> String {
    match n {
        0 => "Nenhuma música ainda".into(),
        1 => "1 música".into(),
        n => format!("{n} músicas"),
    }
}

#[component]
fn FilterSwitch() -> Element {
    let mut nav = use_context::<Nav>();
    let current = *nav.library_filter.read();
    rsx! {
        div { class: "search-tabs library-switch", role: "group", "aria-label": "Origem da biblioteca",
            for (filter, label) in [
                (LibraryFilter::All, "Tudo"),
                (LibraryFilter::YouTube, "YouTube Music"),
                (LibraryFilter::Computer, "Neste computador"),
            ] {
                button {
                    key: "{label}",
                    r#type: "button",
                    "aria-pressed": "{current == filter}",
                    class: if current == filter { "search-tag-chip active" } else { "search-tag-chip" },
                    onclick: move |_| nav.library_filter.set(filter),
                    if filter == LibraryFilter::YouTube {
                        YtMusicMark { size: 16 }
                    } else if filter == LibraryFilter::Computer {
                        Icon { svg: icons::MONITOR, size: 16 }
                    }
                    span { "{label}" }
                }
            }
        }
    }
}

#[component]
fn LikedTile(connected: bool) -> Element {
    let mut nav = use_context::<Nav>();
    let data = use_context::<UserData>();
    let label = if connected && *data.likes_loading.read() {
        "Carregando…".to_owned()
    } else {
        count_label(data.liked.read().len())
    };
    rsx! {
        div { class: "playlist-card glass-panel", id: "library-liked",
            button {
                r#type: "button",
                class: "card-hit",
                "aria-label": "Abrir músicas curtidas",
                onclick: move |_| nav.tab.set(Tab::Liked),
            }
            div { class: "card-thumb-wrap library-liked-cover",
                Icon { svg: icons::HEART, size: 56, fill: "currentColor" }
                if connected {
                    OriginBadge { origin: Origin::YouTube }
                }
            }
            div { class: "card-info",
                h3 { class: "card-title", "Músicas curtidas" }
                p { class: "card-subtitle", "{label}" }
            }
        }
    }
}

#[component]
fn OwnPlaylistTile(playlist: Playlist) -> Element {
    let mut nav = use_context::<Nav>();
    let id = playlist.id.clone();
    let label = count_label(playlist.tracks.len());
    let covers: std::collections::HashSet<&str> = playlist
        .tracks
        .iter()
        .map(|t: &Track| t.cover.as_str())
        .filter(|c| !c.is_empty())
        .collect();
    let mosaic = covers.len() > 1;
    let cover = playlist
        .tracks
        .iter()
        .map(|t| t.cover.clone())
        .find(|c| !c.is_empty())
        .unwrap_or_default();
    rsx! {
        div { class: "playlist-card glass-panel is-own",
            button {
                r#type: "button",
                class: "card-hit",
                "aria-label": "Abrir playlist {playlist.name}",
                onclick: move |_| {
                    nav.local_playlist.set(id.clone());
                    nav.tab.set(Tab::LocalPlaylist);
                },
            }
            div { class: "card-thumb-wrap",
                if mosaic {
                    MosaicCover { tracks: std::rc::Rc::new(playlist.tracks.clone()), alt: "" }
                } else {
                    CoverImage { src: cover, alt: "" }
                }
                OriginBadge { origin: Origin::Computer }
            }
            div { class: "card-info",
                h3 { class: "card-title", "{playlist.name}" }
                p { class: "card-subtitle", "{label}" }
            }
        }
    }
}

#[component]
pub fn LibraryView() -> Element {
    let mut nav = use_context::<Nav>();
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let local = use_context::<Local>();
    let own = use_context::<Playlists>();
    let connected = *player.connected.read();
    let filter = *nav.library_filter.read();
    let online = connected && filter != LibraryFilter::Computer;
    let on_disk = !connected || filter != LibraryFilter::YouTube;

    let mut show_private = use_signal(|| false);
    let mut sort_az = use_signal(|| false);
    let mut typed = use_signal(String::new);
    let query = if connected {
        typed.read().clone()
    } else {
        nav.search.read().clone()
    };
    let wanted = normalize(query.trim());
    let matches = |title: &str| wanted.is_empty() || normalize(title).contains(&wanted);

    let q = use_ytm::<LibraryData>(
        connected.then(|| "library".into()),
        "ytm_library",
        json!({}),
    );
    let reload = q.reload;
    let account: Vec<_> = q
        .data
        .as_ref()
        .filter(|_| online)
        .map(|d| {
            d.playlists
                .iter()
                .filter(|p| !is_system_playlist(&p.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let private_count = account.iter().filter(|p| data.is_private(&p.id)).count();
    let with_private = show_private();
    let mut saved: Vec<_> = data
        .saved
        .read()
        .iter()
        .filter(|s| online && account.iter().all(|p| p.id != s.card.id))
        .filter(|s| matches(&s.card.title))
        .map(|s| s.card.clone())
        .collect();
    let (mut albums, mut playlists): (Vec<_>, Vec<_>) = account
        .into_iter()
        .filter(|p| with_private || !data.is_private(&p.id))
        .filter(|p| matches(&p.title))
        .partition(|p| p.kind == "album");
    let mut mine: Vec<_> = if on_disk {
        own.list
            .read()
            .iter()
            .filter(|p| matches(&p.name))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let az = sort_az();
    if az {
        for list in [&mut saved, &mut albums, &mut playlists] {
            list.sort_by(|a, b| collate(&a.title, &b.title));
        }
        mine.sort_by(|a, b| collate(&a.name, &b.name));
    }
    let liked = (online || !connected) && matches("Músicas curtidas");
    let shown = usize::from(liked) + saved.len() + playlists.len() + mine.len();
    let settled = !online || (!q.loading && q.error.is_none());
    let busy = *local.busy.read();
    let total = local.tracks.read().len();
    let songs = on_disk && (total > 0 || busy || !online);
    let private_label = if with_private {
        "Ocultar playlists privadas".to_owned()
    } else {
        format!("Mostrar playlists privadas ({private_count})")
    };

    rsx! {
        div { class: "library-view local-view",
            div { class: "section-header library-head",
                h1 { class: "section-title", "Biblioteca" }
                div { class: "library-actions",
                    button {
                        r#type: "button",
                        id: "btn-library-new-playlist",
                        class: "btn btn--secondary",
                        onclick: move |_| nav.new_playlist.set(Some(if online { NewPlaylistIn::Account } else { NewPlaylistIn::Computer })),
                        Icon { svg: icons::PLUS, size: 18 }
                        span { "Nova playlist" }
                    }
                    if on_disk {
                        button {
                            r#type: "button",
                            id: "btn-add-folder",
                            class: if total == 0 && !connected { "btn btn--primary" } else { "btn btn--secondary" },
                            disabled: busy,
                            onclick: move |_| local.add(true),
                            Icon { svg: icons::PLUS, size: 18 }
                            span { "Adicionar pasta" }
                        }
                    }
                    if on_disk || private_count > 0 {
                        MoreMenu { label: "Mais opções da biblioteca",
                            if on_disk {
                                button { r#type: "button", role: "menuitem", id: "btn-add-files", disabled: busy, onclick: move |_| local.add(false),
                                    Icon { svg: icons::FILE_TEXT, size: 18 }
                                    span { "Adicionar arquivos" }
                                }
                                button { r#type: "button", role: "menuitem", id: "btn-refresh-local", disabled: busy || total == 0, onclick: move |_| local.refresh(),
                                    Icon { svg: icons::REFRESH_CW, size: 18 }
                                    span { "Atualizar pastas" }
                                }
                            }
                            if private_count > 0 {
                                button { r#type: "button", role: "menuitem", id: "btn-show-private", onclick: move |_| show_private.toggle(),
                                    Icon { svg: if with_private { icons::EYE_OFF } else { icons::EYE }, size: 18 }
                                    span { "{private_label}" }
                                }
                            }
                        }
                    }
                }
            }
            if connected {
                FilterSwitch {}
                SearchField { query: query.clone(), on_query: move |v| typed.set(v), placeholder: "Buscar na biblioteca" }
            } else {
                p { class: "library-connect",
                    span { "Suas músicas e playlists deste computador." }
                    button { r#type: "button", class: "btn section-more-btn", id: "btn-library-connect", onclick: move |_| player.show_account_modal.set(true),
                        YtMusicMark { size: 16 }
                        span { "Conectar o YouTube Music" }
                    }
                }
            }
            if online {
                AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| reload.run() }
            }
            if shown > 0 {
                section { class: "content-section", id: "library-playlists",
                    div { class: "section-header",
                        h2 { class: "section-title", "Playlists" }
                        if shown > 2 {
                            button {
                                r#type: "button",
                                class: if az { "search-tag-chip active" } else { "search-tag-chip" },
                                "aria-pressed": "{az}",
                                title: "Ordenar por nome",
                                onclick: move |_| sort_az.toggle(),
                                "A–Z"
                            }
                        }
                    }
                    div { class: "playlists-grid",
                        if liked {
                            LikedTile { connected }
                        }
                        for pl in playlists {
                            PlaylistCardView { key: "{pl.id}", playlist: pl, savable: false, show_private: with_private, origin: true }
                        }
                        for pl in saved {
                            PlaylistCardView { key: "saved-{pl.id}", playlist: pl, community: true, removable: true, origin: true }
                        }
                        for p in mine {
                            OwnPlaylistTile { key: "{p.id}", playlist: p }
                        }
                    }
                }
            }
            if !albums.is_empty() {
                section { class: "content-section", id: "library-albums",
                    div { class: "section-header", h2 { class: "section-title", "Álbuns" } }
                    div { class: "playlists-grid",
                        for pl in albums.iter().cloned() {
                            PlaylistCardView { key: "{pl.id}", playlist: pl, savable: false, origin: true }
                        }
                    }
                }
            }
            if songs {
                LocalSongs { query: query.clone(), only: !online }
            } else if settled && shown == 0 && albums.is_empty() {
                EmptyState { icon: icons::SEARCH_X, title: "Nada encontrado", text: "Nada em “{query.trim()}”." }
            }
        }
    }
}
