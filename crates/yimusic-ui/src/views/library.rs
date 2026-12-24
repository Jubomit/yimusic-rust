use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{LibraryData, PlaylistData, Track};

use crate::bridge;
use crate::cache::use_ytm;
use crate::components::shared::{
    play_all, AsyncState, EmptyState, LibrarySwitch, PlaylistCardView, TrackCard,
};
use crate::dom::{self, sleep_ms};
use crate::downloads::{offline_summary, Downloads};
use crate::icons::{self, Icon};
use crate::state::{Nav, Player, Tab};
use crate::tracklist::{collate, normalize};
use crate::userdata::UserData;

pub fn is_system_playlist(id: &str) -> bool {
    matches!(id, "LM" | "SE")
}

#[component]
pub fn LibraryView() -> Element {
    let mut nav = use_context::<Nav>();
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let mut show_private = use_signal(|| false);
    let mut search_text = use_signal(String::new);
    let mut query = use_signal(String::new);
    let mut generation = use_signal(|| 0u32);
    let mut sort_az = use_signal(|| false);
    let mut show_all_recent = use_signal(|| false);
    let q = use_ytm::<LibraryData>(Some("library".into()), "ytm_library", json!({}));
    let reload = q.reload;

    let mut set_search = move |value: String| {
        search_text.set(value.clone());
        generation += 1;
        if value.is_empty() {
            query.set(String::new());
            return;
        }
        let mine = *generation.peek();
        spawn(async move {
            sleep_ms(200).await;
            if *generation.peek() == mine {
                query.set(value);
            }
        });
    };

    let all: Vec<_> = q
        .data
        .as_ref()
        .map(|d| {
            d.playlists
                .iter()
                .filter(|p| !is_system_playlist(&p.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let private_count = all.iter().filter(|p| data.is_private(&p.id)).count();
    let showing_private = show_private();
    let fq = normalize(query().trim());
    let mut playlists: Vec<_> = all
        .iter()
        .filter(|p| showing_private || !data.is_private(&p.id))
        .filter(|p| fq.is_empty() || normalize(&p.title).contains(&fq))
        .cloned()
        .collect();
    if sort_az() {
        playlists.sort_by(|a, b| collate(&a.title, &b.title));
    }

    let liked_count = data.liked.read().len();
    let likes_loading = *data.likes_loading.read();
    let downloads = use_context::<Downloads>();
    let show_downloads = yimusic_types::containment::YOUTUBE_DOWNLOADS_ENABLED
        || *downloads.downloaded_count.read() > 0;
    let downloads_label = offline_summary(
        *downloads.downloaded_count.read(),
        *downloads.total_bytes.read(),
    );
    let saved = data.saved.read().clone();
    let history: Vec<Track> = data
        .history
        .read()
        .iter()
        .map(|h| h.track.clone())
        .collect();
    let history = Rc::new(history);
    let recent: Vec<Track> = if show_all_recent() {
        history.to_vec()
    } else {
        history.iter().take(4).cloned().collect()
    };
    let first_saved = saved.first().map(|s| s.card.clone());
    let saved_label = match saved.len() {
        0 => "Nenhuma playlist salva".to_owned(),
        1 => "1 playlist salva".to_owned(),
        n => format!("{n} playlists salvas"),
    };
    let private_label = if showing_private {
        "Ocultar privadas".to_owned()
    } else {
        format!("Mostrar privadas ({private_count})")
    };
    let all_recent = show_all_recent();
    let az = sort_az();
    let recent_label = if all_recent {
        "Ver menos".to_owned()
    } else {
        format!("Mostrar ({})", history.len())
    };
    let liked_label = if likes_loading {
        "Carregando…".to_owned()
    } else {
        // UX-07: plural correto.
        match liked_count {
            1 => "1 faixa salva".to_owned(),
            n => format!("{n} faixas salvas"),
        }
    };
    let q_text = query();

    rsx! {
        div { class: "library-view",
            LibrarySwitch {}
            div { class: "section-header",
                div {
                    h1 { class: "section-title", "Biblioteca" }
                }
            }
            div { class: "library-quick-cards",
                div {
                    class: "lib-card liked-gradient",
                    button {
                        r#type: "button",
                        class: "lib-card-hit",
                        "aria-label": "Abrir músicas curtidas",
                        onclick: move |_| nav.tab.set(Tab::Liked),
                    }
                    div { class: "lib-card-icon", Icon { svg: icons::HEART, size: 32, fill: "currentColor" } }
                    div { class: "lib-card-info",
                        h2 { "Músicas Curtidas" }
                        p { "{liked_label}" }
                    }
                    button {
                        class: "lib-play-hover",
                        "aria-label": "Reproduzir músicas curtidas",
                        onclick: move |_| {
                            spawn(async move {
                                let liked_ids = data.liked.peek().clone();
                                if let Ok(liked) = bridge::invoke::<_, PlaylistData>("ytm_liked", &json!({})).await {
                                    let tracks: Vec<Track> = liked
                                        .tracks
                                        .into_iter()
                                        .filter(|t| liked_ids.is_empty() || liked_ids.contains(&t.id))
                                        .collect();
                                    if let Some(first) = tracks.first() {
                                        player.play_track(first, &tracks);
                                        return;
                                    }
                                }
                                let local: Vec<Track> = data.liked_tracks.peek().values().cloned().collect();
                                match local.first() {
                                    Some(first) => player.play_track(first, &local),
                                    None => nav.tab.set(Tab::Liked),
                                }
                            });
                        },
                        Icon { svg: icons::PLAY, size: 20, fill: "currentColor" }
                    }
                }
                div {
                    class: "lib-card saved-gradient",
                    button {
                        r#type: "button",
                        class: "lib-card-hit",
                        "aria-label": "Ir para playlists salvas",
                        onclick: move |_| {
                            if let Some(el) = dom::element_by_id("saved-playlists-section") {
                                dom::scroll_into_view_smooth(&el);
                            }
                        },
                    }
                    div { class: "lib-card-icon", Icon { svg: icons::BOOKMARK, size: 32 } }
                    div { class: "lib-card-info",
                        h2 { "Playlists Salvas" }
                        p { "{saved_label}" }
                    }
                    if let Some(first) = first_saved {
                        button {
                            r#type: "button",
                            class: "lib-play-hover",
                            "aria-label": "Reproduzir primeira playlist salva",
                            onclick: move |_| {
                                let first = first.clone();
                                spawn(async move {
                                    if let Ok(d) = bridge::invoke::<_, PlaylistData>("ytm_playlist", &json!({ "id": first.id })).await {
                                        if let Some(t) = d.tracks.first() {
                                            player.play_track(t, &d.tracks);
                                            return;
                                        }
                                    }
                                    nav.open_playlist(first);
                                });
                            },
                            Icon { svg: icons::PLAY, size: 20, fill: "currentColor" }
                        }
                    }
                }
                if show_downloads {
                div {
                    class: "lib-card downloads-gradient",
                    button {
                        r#type: "button",
                        class: "lib-card-hit",
                        "aria-label": "Abrir downloads offline",
                        onclick: move |_| nav.tab.set(Tab::Downloads),
                    }
                    div { class: "lib-card-icon", Icon { svg: icons::DOWNLOAD_CLOUD, size: 32 } }
                    div { class: "lib-card-info",
                        h2 { "Downloads Offline" }
                        p { "{downloads_label}" }
                    }
                    button {
                        r#type: "button",
                        class: "lib-play-hover",
                        "aria-label": "Reproduzir downloads offline",
                        onclick: move |_| {
                            let state = downloads.state.peek().clone();
                            if state.tracks.is_empty() {
                                nav.tab.set(Tab::Downloads);
                            } else {
                                play_all(player, data, &state.tracks, false);
                            }
                        },
                        Icon { svg: icons::PLAY, size: 20, fill: "currentColor" }
                    }
                }
                }
            }
            if !history.is_empty() {
                section { class: "content-section",
                    div { class: "section-header",
                        div { class: "lib-section-heading",
                            Icon { svg: icons::CLOCK, size: 18 }
                            h2 { class: "section-title", "Tocadas Recentemente" }
                        }
                        if history.len() > 4 {
                            button {
                                r#type: "button",
                                class: "search-tag-chip",
                                "aria-expanded": "{all_recent}",
                                onclick: move |_| show_all_recent.toggle(),
                                "{recent_label}"
                            }
                        }
                    }
                    div { class: "quick-picks-grid",
                        for t in recent {
                            TrackCard { key: "hist-{t.id}", track: t.clone(), queue: history.clone() }
                        }
                    }
                }
            }
            section { class: "content-section",
                div { class: "section-header",
                    h2 { class: "section-title", "Playlists Criadas e Salvas" }
                    if private_count > 0 {
                        button {
                            r#type: "button",
                            class: "btn btn--secondary btn--lg hero-shuffle-btn",
                            "aria-pressed": "{showing_private}",
                            onclick: move |_| show_private.toggle(),
                            Icon { svg: if showing_private { icons::EYE_OFF } else { icons::EYE }, size: 16 }
                            span { "{private_label}" }
                        }
                    }
                }
                if all.len() > 1 {
                    div { class: "tracks-toolbar",
                        div { class: "tracks-search",
                            Icon { svg: icons::SEARCH, size: 16 }
                            input {
                                r#type: "text",
                                value: "{search_text}",
                                oninput: move |e| set_search(e.value()),
                                onkeydown: move |e| {
                                    if e.key() == Key::Escape && !search_text.peek().is_empty() {
                                        e.stop_propagation();
                                        set_search(String::new());
                                    }
                                },
                                placeholder: "Buscar playlists e álbuns",
                                "aria-label": "Buscar playlists e álbuns",
                                maxlength: "100",
                            }
                            if !q_text.is_empty() {
                                button { r#type: "button", class: "tracks-search-clear", "aria-label": "Limpar busca", onclick: move |_| set_search(String::new()),
                                    Icon { svg: icons::X, size: 14 }
                                }
                            }
                        }
                        button {
                            r#type: "button",
                            class: if az { "search-tag-chip active" } else { "search-tag-chip" },
                            "aria-pressed": "{az}",
                            onclick: move |_| sort_az.toggle(),
                            "A–Z"
                        }
                    }
                }
                AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| reload.run() }
                if !q.loading && q.error.is_none() && playlists.is_empty() {
                    if q_text.trim().is_empty() {
                        EmptyState {
                            icon: icons::LIST_MUSIC,
                            title: "Nenhuma playlist na sua biblioteca",
                            text: "Crie uma playlist pelo menu de uma faixa ou salve uma no YouTube Music.",
                        }
                    } else {
                        EmptyState { icon: icons::SEARCH, title: "Nenhuma playlist encontrada", text: "Nada em “{q_text.trim()}”." }
                    }
                }
                div { class: "playlists-grid",
                    for pl in playlists {
                        PlaylistCardView { key: "{pl.id}", playlist: pl, savable: false, show_private: showing_private }
                    }
                }
            }
            section { class: "content-section", id: "saved-playlists-section",
                div { class: "section-header",
                    div { class: "lib-section-heading",
                        Icon { svg: icons::USERS, size: 18 }
                        h2 { class: "section-title", "Playlists Salvas" }
                    }
                    if !saved.is_empty() {
                    }
                }
                if saved.is_empty() {
                    EmptyState {
                        icon: icons::BOOKMARK,
                        title: "Nenhuma playlist salva",
                        text: "Abra uma playlist de outra pessoa e use o ícone de marcar para salvá-la aqui.",
                    }
                }
                div { class: "playlists-grid",
                    for s in saved {
                        PlaylistCardView { key: "community-{s.card.id}", playlist: s.card.clone(), community: true, removable: true }
                    }
                }
            }
        }
    }
}
