use std::collections::HashSet;
use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{containment, PlaylistData, Track};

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
    let q = use_ytm::<PlaylistData>(
        (!containment::LOCAL_ONLY).then(|| "liked".into()),
        "ytm_liked",
        json!({}),
    );
    let reload = q.reload;
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());

    let account = q.data.clone();
    use_effect(use_reactive!(|account| {
        if let Some(d) = account {
            data.add_account_likes(&d.tracks);
        }
    }));

    let account_data = q.data.clone();
    let liked_ids = data.liked.read().clone();
    let mut session: Vec<Track> = data.liked_tracks.read().values().cloned().collect();
    if containment::LOCAL_ONLY {
        let local = use_context::<crate::local::Local>();
        session.extend(local.tracks.read().iter().cloned());
        session.extend(player.links.list.read().iter().cloned());
        session.extend(data.history.read().iter().map(|h| h.track.clone()));
    }
    let liked_memo = use_memo(use_reactive!(|(account_data, liked_ids, session)| {
        let liked_set: HashSet<&str> = liked_ids.iter().map(String::as_str).collect();
        let mut seen = HashSet::new();
        let liked: Vec<Track> = account_data
            .iter()
            .flat_map(|d| d.tracks.iter())
            .chain(session.iter())
            .filter(|t| liked_set.contains(t.id.as_str()) && seen.insert(t.id.clone()))
            .cloned()
            .collect();
        Rc::new(liked)
    }));
    let visible = use_memo(move || {
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&liked_memo(), &query()),
            &sort(),
        ))
    });
    let total = liked_memo().len();
    let visible = visible();
    let (v1, v2) = (visible.clone(), visible.clone());
    let q_text = query();

    rsx! {
        div { class: "liked-view",
            div { class: "playlist-detail-hero liked-hero",
                div { class: "detail-cover-box liked-box",
                    Icon { svg: icons::HEART, size: 80, fill: "currentColor" }
                }
                div { class: "detail-meta",
                    h1 { class: "detail-title", "Músicas Curtidas" }
                    p { class: "detail-desc", if containment::LOCAL_ONLY { "As músicas que você curtiu neste computador." } else { "Suas músicas curtidas no YouTube Music." } }
                    div { class: "detail-stats", span { "Você • {total} músicas" } }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            button { class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Reproduzir Tudo" }
                            }
                            button { class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                            if !containment::LOCAL_ONLY {
                            crate::components::shared::DownloadAllButton { tracks: visible.clone(), label: "Músicas Curtidas", done_word: "Baixadas" }
                            }
                        }
                    }
                }
            }
            div { class: "tracks-table-container",
                AsyncState {
                    loading: !containment::LOCAL_ONLY && q.loading && total == 0,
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
                } else if containment::LOCAL_ONLY || (!q.loading && q.error.is_none()) {
                    EmptyState {
                        icon: icons::MUSIC,
                        title: "Nenhuma música curtida ainda",
                        text: if containment::LOCAL_ONLY { "Clique no coração de uma música para guardá-la aqui." } else { "Clique no coração de uma música para salvá-la aqui e na sua conta." },
                    }
                }
            }
        }
    }
}
