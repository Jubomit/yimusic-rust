use std::rc::Rc;

use dioxus::prelude::*;

use crate::components::shared::{
    play_all, AsyncState, EmptyState, MosaicCover, TrackToolbar, TracksHeader, VirtualTrackList,
};
use crate::icons::{self, Icon};
use crate::local::Local;
use crate::state::{Nav, Player};
use crate::tracklist;
use crate::userdata::UserData;

fn length(secs: f64) -> String {
    let minutes = (secs / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[component]
pub fn LocalView() -> Element {
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let local = use_context::<Local>();
    let mut nav = use_context::<Nav>();
    let mut sort = use_signal(|| "default".to_owned());
    let tracks = local.tracks.read().clone();
    let busy = *local.busy.read();
    let progress = *local.progress.read();
    let visible = use_memo(move || {
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&local.tracks.read(), &nav.search.read()),
            &sort(),
        ))
    })();
    let (v1, v2) = (visible.clone(), visible.clone());
    let total = tracks.len();
    let query = nav.search.read().clone();
    let secs: f64 = tracks.iter().map(|t| t.duration).sum();
    let covers = tracks
        .iter()
        .map(|t| t.cover.as_str())
        .filter(|c| !c.is_empty())
        .collect::<std::collections::HashSet<_>>()
        .len();

    rsx! {
        div { class: "local-view",
            div { class: "playlist-detail-hero",
                div { class: "detail-cover-box local-box",
                    if covers > 1 {
                        MosaicCover { tracks: tracks.clone(), alt: "Capas da sua biblioteca" }
                    } else {
                        Icon { svg: icons::MUSIC, size: 80, stroke_width: 1.8 }
                    }
                }
                div { class: "detail-meta",
                    h1 { class: "detail-title", "Suas músicas" }
                    p { class: "detail-desc", "Arquivos deste computador. Tocam sem internet e sem conta." }
                    if total > 0 {
                        div { class: "detail-stats",
                            span { if total == 1 { "1 música" } else { "{total} músicas" } " • {length(secs)}" }
                        }
                    }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            button { r#type: "button", class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Reproduzir tudo" }
                            }
                            button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                        }
                        button {
                            r#type: "button",
                            id: "btn-add-folder",
                            class: if total == 0 { "btn btn--primary btn--lg hero-play-btn" } else { "btn btn--secondary btn--lg hero-shuffle-btn" },
                            disabled: busy,
                            onclick: move |_| local.add(true),
                            Icon { svg: icons::PLUS, size: 18 }
                            span { "Adicionar pasta" }
                        }
                        button { r#type: "button", id: "btn-add-files", class: "btn btn--secondary btn--lg hero-shuffle-btn", disabled: busy, onclick: move |_| local.add(false),
                            Icon { svg: icons::FILE_TEXT, size: 18 }
                            span { "Adicionar arquivos" }
                        }
                        if total > 0 {
                            button { r#type: "button", id: "btn-refresh-local", class: "btn btn--secondary btn--lg hero-shuffle-btn", disabled: busy, onclick: move |_| local.refresh(),
                                Icon { svg: icons::REFRESH_CW, size: 18, class: if busy { "animate-spin" } else { "" } }
                                span { "Atualizar" }
                            }
                        }
                    }
                    if busy {
                        div { class: "local-progress", role: "status",
                            if progress.total > 0 {
                                "Lendo {progress.done} de {progress.total}…"
                            } else {
                                "Procurando músicas…"
                            }
                        }
                    }
                }
            }
            div { class: "tracks-table-container",
                AsyncState { loading: *local.loading.read() && total == 0, error: None, list: true, label: "Carregando suas músicas…" }
                if total > 0 {
                    TrackToolbar {
                        key: "{query}",
                        query: query.clone(),
                        on_query: move |v| nav.search.set(v),
                        sort: sort(),
                        on_sort: move |v| sort.set(v),
                        shown: visible.len(),
                        total,
                    }
                    if visible.is_empty() {
                        EmptyState {
                            icon: icons::SEARCH_X,
                            title: "Nenhuma música encontrada",
                            text: "Nada em “{query.trim()}”. Tente outro título, artista ou álbum.",
                        }
                    } else {
                        div { class: "top-tracks-table",
                            TracksHeader {}
                            VirtualTrackList { tracks: visible.clone(), queue: visible.clone() }
                        }
                    }
                } else if !*local.loading.read() && !busy {
                    EmptyState {
                        icon: icons::MUSIC,
                        title: "Sua biblioteca está vazia",
                        text: "Adicione uma pasta com MP3, FLAC, M4A, OGG, Opus, WebM ou WAV. Os arquivos ficam onde estão.",
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::length;

    #[test]
    fn total_length_is_readable() {
        assert_eq!(length(200.0), "3 min");
        assert_eq!(length(3600.0), "1 h");
        assert_eq!(length(5000.0), "1 h 23 min");
    }
}
