use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{ArtistData, ArtistRef, Track};

use crate::cache::use_ytm;
use crate::components::shared::{
    play_all, use_hero_accent, AsyncState, CoverImage, EmptyState, PlaylistCardView, TrackCard,
    TrackToolbar, TracksHeader, VirtualTrackList,
};
use crate::dom;
use crate::icons::{self, Icon};
use crate::state::{Nav, Player, Tab};
use crate::tracklist;
use crate::userdata::UserData;

const SONGS_ID: &str = "artist-songs";

fn go_back(mut nav: Nav) {
    nav.playlist_highlight.set(None);
    let back = nav.artist_return.peek().clone();
    let tab = match back {
        Some((Tab::PlaylistDetail, Some(pl))) => {
            nav.playlist.set(Some(pl));
            Tab::PlaylistDetail
        }
        Some((tab, _)) if tab != Tab::ArtistDetail && tab != Tab::PlaylistDetail => tab,
        _ => Tab::Home,
    };
    nav.tab.set(tab);
    nav.artist_return.set(None);
}

#[component]
pub fn ArtistView(artist: ArtistRef) -> Element {
    let nav = use_context::<Nav>();
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let q = use_ytm::<ArtistData>(
        Some(format!("artist:{}", artist.id)),
        "ytm_artist",
        json!({ "id": artist.id }),
    );
    let reload = q.reload;
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());
    let mut bio_open = use_signal(|| false);

    let ad = q.data.clone();
    // Mesmo esquema da PlaylistDetailView: clonar faixas, filtrar e ordenar
    // só quando os dados, a busca ou a ordenação mudam, não a cada render.
    let ad_for_tracks = ad.clone();
    let tracks_memo = use_memo(use_reactive!(|ad_for_tracks| {
        Rc::new(
            ad_for_tracks
                .as_ref()
                .map(|d| d.tracks.clone())
                .unwrap_or_default(),
        )
    }));
    let visible_memo = use_memo(move || {
        let tracks = tracks_memo();
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&tracks, &query()),
            &sort(),
        ))
    });
    let tracks: Rc<Vec<Track>> = tracks_memo();
    let visible = visible_memo();
    let cover = ad.as_ref().map(|d| d.cover.clone()).unwrap_or_default();
    let accent = use_hero_accent(
        cover.clone(),
        tracks.first().map(|t| t.color.clone()).unwrap_or_default(),
    );
    let name = ad
        .as_ref()
        .map(|d| d.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| artist.name.clone());
    let description = ad
        .as_ref()
        .map(|d| d.description.clone())
        .unwrap_or_default();
    let bio_long = description.chars().count() > 200;
    let sections = ad.as_ref().map(|d| d.sections.clone()).unwrap_or_default();
    let empty = !q.loading && q.error.is_none() && tracks.is_empty() && sections.is_empty();
    let stats = if tracks.is_empty() {
        "YouTube Music".to_owned()
    } else {
        format!("YouTube Music • {} músicas", tracks.len())
    };
    let top: Vec<Track> = tracks.iter().take(5).cloned().collect();
    let (v1, v2) = (visible.clone(), visible.clone());
    let q_text = query();
    let open = bio_open();
    let hero_style = if accent.is_empty() {
        String::new()
    } else {
        format!("--hero-accent: {accent};")
    };

    rsx! {
        div { class: "artist-view animate-fade-in",
            button { r#type: "button", class: "btn btn--secondary artist-back-btn", onclick: move |_| go_back(nav),
                Icon { svg: icons::ARROW_LEFT, size: 16 }
                span { "Voltar" }
            }
            div { class: "playlist-detail-hero artist-hero", style: "{hero_style}",
                div { class: "detail-cover-box artist-cover-box",
                    if cover.is_empty() {
                        Icon { svg: icons::USER_ROUND, size: 72 }
                    } else {
                        CoverImage { src: cover.clone(), alt: name.clone() }
                    }
                }
                div { class: "detail-meta",
                    span { class: "detail-type", "ARTISTA" }
                    h1 { class: "detail-title", "{name}" }
                    if !description.is_empty() {
                        p { class: if open { "detail-desc artist-desc bio-open" } else { "detail-desc artist-desc" }, "{description}" }
                        if bio_long {
                            button { r#type: "button", class: "bio-toggle", onclick: move |_| bio_open.toggle(),
                                if open { "Menos" } else { "Mais" }
                            }
                        }
                    }
                    div { class: "detail-stats", span { "{stats}" } }
                    if !visible.is_empty() {
                        div { class: "detail-actions-row",
                            button { class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Reproduzir" }
                            }
                            button { class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                        }
                    }
                }
            }
            AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| reload.run(), list: true }
            if empty {
                EmptyState { icon: icons::USER_ROUND, title: "Nada encontrado para este artista", text: "O YouTube Music não devolveu músicas para esse perfil." }
            }
            if !tracks.is_empty() {
                section { class: "content-section",
                    div { class: "section-header",
                        h2 { class: "section-title", "Top músicas" }
                        button {
                            r#type: "button",
                            class: "btn btn--secondary section-more-btn",
                            onclick: move |_| {
                                if let Some(el) = dom::element_by_id(SONGS_ID) {
                                    dom::scroll_into_view_smooth(&el);
                                }
                            },
                            "Ver tudo"
                        }
                    }
                    div { class: "quick-picks-grid",
                        for t in top {
                            TrackCard { key: "{t.id}", track: t.clone(), queue: tracks.clone() }
                        }
                    }
                }
                section { class: "content-section artist-songs", id: SONGS_ID,
                    div { class: "section-header", h2 { class: "section-title", "Músicas" } }
                    TrackToolbar {
                        query: q_text.clone(),
                        on_query: move |v| query.set(v),
                        sort: sort(),
                        on_sort: move |v| sort.set(v),
                        shown: visible.len(),
                        total: tracks.len(),
                    }
                    if visible.is_empty() {
                        EmptyState {
                            icon: icons::SEARCH_X,
                            title: "Nenhuma música encontrada",
                            text: "Nada em “{q_text.trim()}”. Tente outro título ou álbum.",
                        }
                    } else {
                        div { class: "top-tracks-table",
                            TracksHeader {}
                            VirtualTrackList { tracks: visible.clone(), queue: visible.clone() }
                        }
                    }
                }
            }
            for (i, section) in sections.into_iter().enumerate() {
                {
                    let queue = Rc::new(section.tracks.clone());
                    rsx! {
                        section { key: "{i}-{section.title}", class: "content-section",
                            div { class: "section-header", h2 { class: "section-title", "{section.title}" } }
                            if !section.tracks.is_empty() {
                                div { class: "quick-picks-grid",
                                    for t in section.tracks.iter().cloned() {
                                        TrackCard { key: "{t.id}", track: t, queue: queue.clone() }
                                    }
                                }
                            }
                            if !section.playlists.is_empty() {
                                div { class: "playlists-grid",
                                    for pl in section.playlists.iter().cloned() {
                                        PlaylistCardView { key: "{pl.id}", playlist: pl }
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
