use std::collections::HashSet;
use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{PlaylistData, Track};

use crate::cache::use_ytm;
use crate::components::shared::{
    play_all, AsyncState, EmptyState, TrackToolbar, TracksHeader, VirtualTrackList,
};
use crate::icons::{self, Icon};
use crate::state::Player;
use crate::tracklist;
use crate::userdata::UserData;

#[component]
pub fn LikedView() -> Element {
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let q = use_ytm::<PlaylistData>(Some("liked".into()), "ytm_liked", json!({}));
    let reload = q.reload;
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());

    let account = q.data.clone();
    use_effect(use_reactive!(|account| {
        if let Some(d) = account {
            data.add_account_likes(&d.tracks);
        }
    }));

    // Junta, filtra e ordena só quando curtidas, dados da conta, busca ou
    // ordenação mudam; antes isso rodava (com clones) a cada render.
    let account_data = q.data.clone();
    let liked_memo = use_memo(use_reactive!(|account_data| {
        let liked_ids = data.liked.read();
        let liked_set: HashSet<&str> = liked_ids.iter().map(String::as_str).collect();
        let mut seen = HashSet::new();
        let session = data.liked_tracks.read();
        let liked: Vec<Track> = account_data
            .iter()
            .flat_map(|d| d.tracks.iter())
            .chain(session.values())
            .filter(|t| liked_set.contains(t.id.as_str()) && seen.insert(t.id.clone()))
            .cloned()
            .collect();
        Rc::new(liked)
    }));
    let visible_memo = use_memo(move || {
        let liked = liked_memo();
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&liked, &query()),
            &sort(),
        ))
    });
    let total = liked_memo().len();
    let visible = visible_memo();
    let (v1, v2) = (visible.clone(), visible.clone());
    let q_text = query();

    rsx! {
        div { class: "liked-view animate-fade-in",
            div { class: "playlist-detail-hero liked-hero",
                div { class: "detail-cover-box liked-box",
                    Icon { svg: icons::HEART, size: 80, fill: "#ffffff" }
                }
                div { class: "detail-meta",
                    span { class: "detail-type", "PLAYLIST AUTOMÁTICA" }
                    h1 { class: "detail-title", "Músicas Curtidas" }
                    p { class: "detail-desc", "Suas músicas curtidas no YouTube Music." }
                    div { class: "detail-stats", span { "Você • {total} músicas" } }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            button { class: "hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Reproduzir Tudo" }
                            }
                            button { class: "hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                            crate::components::shared::DownloadAllButton { tracks: visible.clone(), label: "Músicas Curtidas", done_word: "Baixadas" }
                        }
                    }
                }
            }
            div { class: "tracks-table-container",
                AsyncState {
                    loading: q.loading && total == 0,
                    error: if total == 0 { q.error.clone() } else { None },
                    on_retry: move |_| reload.run(),
                    list: true,
                }
                if total > 0 {
                    TrackToolbar {
                        query: q_text.clone(),
                        on_query: move |v| query.set(v),
                        sort: sort(),
                        on_sort: move |v| sort.set(v),
                        shown: visible.len(),
                        total,
                    }
                    if visible.is_empty() {
                        EmptyState {
                            icon: icons::SEARCH_X,
                            title: "Nenhuma música encontrada",
                            text: "Nada em “{q_text.trim()}”. Tente outro título, artista ou álbum.",
                        }
                    } else {
                        div { class: "top-tracks-table",
                            TracksHeader {}
                            VirtualTrackList { tracks: visible.clone(), queue: visible.clone() }
                        }
                    }
                } else if !q.loading && q.error.is_none() {
                    EmptyState {
                        icon: icons::MUSIC,
                        title: "Nenhuma música curtida ainda",
                        text: "Clique no coração de uma música para salvá-la aqui e na sua conta.",
                    }
                }
            }
        }
    }
}
