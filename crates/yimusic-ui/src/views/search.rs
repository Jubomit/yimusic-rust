use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{ArtistRef, SearchResult};

use crate::cache::use_ytm;
use crate::components::shared::{
    ArtistLink, AsyncState, CoverImage, EmptyState, PlaylistCardView, TrackListSection,
    VirtualTrackList,
};
use crate::dom::sleep_ms;
use crate::icons::{self, Icon};
use crate::state::{Nav, Player};
use crate::userdata::UserData;

const SUGGESTIONS: [&str; 6] = [
    "Top Brasil",
    "Lo-Fi",
    "Rock clássico",
    "Sertanejo",
    "Pop",
    "Hip-Hop",
];

const LOCAL_PREVIEW: usize = 4;

const TABS: [(&str, &str); 7] = [
    ("all", "Tudo"),
    ("local", "No computador"),
    ("tracks", "Músicas"),
    ("videos", "Vídeos"),
    ("albums", "Álbuns"),
    ("artists", "Artistas"),
    ("playlists", "Playlists"),
];

fn search_key(term: &str) -> String {
    format!(
        "search:{}",
        term.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    )
}

#[component]
pub fn SearchView() -> Element {
    let mut nav = use_context::<Nav>();
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let typed = nav.search.read().trim().to_owned();
    let mut debounced = use_signal(|| typed.clone());
    let mut tick = use_signal(|| 0u32);
    use_effect(use_reactive!(|typed| {
        let mine = *tick.peek() + 1;
        tick.set(mine);
        if *debounced.peek() == typed {
            return;
        }
        spawn(async move {
            sleep_ms(400).await;
            if *tick.peek() == mine {
                debounced.set(typed);
            }
        });
    }));
    let term = debounced();
    let key = (!term.is_empty()).then(|| search_key(&term));
    let q = use_ytm::<SearchResult>(key, "ytm_search", json!({ "query": term }));
    let reload = q.reload;
    let res = q.data.clone().unwrap_or_default();
    let tracks = Rc::new(res.tracks.clone());
    let videos = Rc::new(res.videos.clone());
    let cards: Vec<_> = res
        .playlists
        .iter()
        .filter(|p| p.kind == "album" || !data.is_private(&p.id))
        .cloned()
        .collect();
    let albums: Vec<_> = cards
        .iter()
        .filter(|p| p.kind == "album")
        .cloned()
        .collect();
    let playlists: Vec<_> = cards
        .iter()
        .filter(|p| p.kind != "album")
        .cloned()
        .collect();
    let artists = res.artists.clone();
    let library = use_context::<crate::local::Local>().tracks.read().clone();
    let on_disk = Rc::new(if term.is_empty() {
        Vec::new()
    } else {
        crate::tracklist::filter_tracks(&library, &term)
    });
    let has_results = on_disk.len()
        + tracks.len()
        + videos.len()
        + artists.len()
        + albums.len()
        + playlists.len()
        > 0;

    let remember_term = term.clone();
    use_effect(use_reactive!(|(remember_term, has_results)| {
        if has_results && !remember_term.is_empty() {
            data.remember_search(&remember_term);
        }
    }));

    let mut tab_state = use_signal(|| (String::new(), "all"));
    let tab = if tab_state.read().0 == term {
        tab_state.read().1
    } else {
        "all"
    };
    let count = |k: &str| match k {
        "local" => on_disk.len(),
        "tracks" => tracks.len(),
        "videos" => videos.len(),
        "albums" => albums.len(),
        "artists" => artists.len(),
        "playlists" => playlists.len(),
        _ => 1,
    };
    let show = |k: &str| tab == "all" || tab == k;
    let history = data.search_history.read().clone();
    let title = if term.is_empty() {
        "Explorar Pesquisa".to_owned()
    } else if res.from_link {
        "Faixa do link".to_owned()
    } else {
        format!("Resultados para \"{term}\"")
    };
    let on_disk_shown = if tab == "all" && on_disk.len() > LOCAL_PREVIEW {
        Rc::new(on_disk[..LOCAL_PREVIEW].to_vec())
    } else {
        on_disk.clone()
    };
    let top = tracks.first().cloned();
    let visible_tabs: Vec<(&str, &str)> = TABS.into_iter().filter(|(k, _)| count(k) > 0).collect();

    rsx! {
        div { class: "search-view",
            div { class: "section-header",
                div {
                    h1 { class: "section-title", "{title}" }
                    if !res.corrected_query.is_empty() {
                        p { class: "search-corrected",
                            "Mostrando resultados para "
                            strong { "{res.corrected_query}" }
                        }
                    }
                }
            }
            if term.is_empty() {
                if !history.is_empty() {
                    div { class: "search-suggestions-row",
                        span { class: "search-row-label", "RECENTES:" }
                        for h in history {
                            {
                                let v = h.clone();
                                rsx! {
                                    button { key: "{h}", class: "search-tag-chip", onclick: move |_| nav.search.set(v.clone()), "{h}" }
                                }
                            }
                        }
                        button {
                            class: "search-tag-chip search-chip-clear",
                            "aria-label": "Limpar buscas recentes",
                            title: "Limpar buscas recentes",
                            onclick: move |_| data.clear_search_history(),
                            Icon { svg: icons::X, size: 12 }
                        }
                    }
                }
                div { class: "search-suggestions-row secondary",
                    span { class: "search-row-label", "POPULARES:" }
                    for s in SUGGESTIONS {
                        button { key: "{s}", class: "search-tag-chip", onclick: move |_| nav.search.set(s.to_owned()), "{s}" }
                    }
                }
                div { class: "search-landing-prompt",
                    div { class: "landing-card glass-panel",
                        Icon { svg: icons::MUSIC, size: 42 }
                        h3 { "Busca no YouTube Music" }
                        p { "Digite o nome de uma música, artista, álbum ou gênero para ouvir instantaneamente." }
                    }
                }
            } else {
                AsyncState {
                    loading: q.loading,
                    error: q.error.clone(),
                    on_retry: move |_| reload.run(),
                    label: "Buscando no YouTube Music...",
                    list: true,
                }
                if !q.loading && q.error.is_none() && !has_results {
                    EmptyState {
                        icon: icons::SEARCH,
                        title: if res.from_link { "Não foi possível abrir este link".to_owned() } else { format!("Nenhum resultado encontrado para \"{term}\"") },
                        text: if res.from_link {
                            "O vídeo pode ter sido removido, ser privado ou o link estar incompleto."
                        } else {
                            "Tente procurar por outro artista, título ou gênero musical."
                        },
                    }
                }
                if has_results {
                    div { class: "search-tabs", role: "group", "aria-label": "Tipo de resultado",
                        for (k, label) in visible_tabs {
                            {
                                let t = term.clone();
                                rsx! {
                                    button {
                                        key: "{k}",
                                        r#type: "button",
                                        "aria-pressed": "{tab == k}",
                                        class: if tab == k { "search-tag-chip active" } else { "search-tag-chip" },
                                        onclick: move |_| tab_state.set((t.clone(), k)),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                if show("local") && !on_disk.is_empty() {
                    section { class: "content-section",
                        h3 { class: "section-title", "No seu computador ({on_disk.len()})" }
                        div { class: "top-tracks-table",
                            VirtualTrackList { tracks: on_disk_shown.clone(), queue: on_disk.clone() }
                        }
                    }
                }
                if show("tracks") && !tracks.is_empty() {
                    if let (true, Some(top)) = (tab == "all", top) {
                        {
                            let (t1, t2) = (top.clone(), top.clone());
                            let (q1, q2) = (tracks.clone(), tracks.clone());
                            let album = if top.album.is_empty() { String::new() } else { format!(" • {}", top.album) };
                            rsx! {
                                section { class: "content-section",
                                    h3 { class: "section-title", "Melhor Resultado" }
                                    div { class: "top-result-card glass-panel", onclick: move |_| player.play_track(&t1, &q1),
                                        CoverImage { src: top.cover.clone(), alt: top.title.clone(), class: "top-result-img" }
                                        div { class: "top-result-info",
                                            span { class: "top-result-type", if top.kind == "video" { "Vídeo" } else { "Música" } }
                                            h2 { class: "top-result-title", "{top.title}" }
                                            p { class: "top-result-artist",
                                                ArtistLink { track: top.clone() }
                                                "{album}"
                                            }
                                        }
                                        button {
                                            class: "top-result-play-btn",
                                            title: "Tocar",
                                            "aria-label": "Tocar",
                                            onclick: move |e| {
                                                e.stop_propagation();
                                                player.play_track(&t2, &q2);
                                            },
                                            Icon { svg: icons::PLAY, size: 22, fill: "currentColor" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    section { class: "content-section",
                        h3 { class: "section-title", "Músicas ({tracks.len()})" }
                        TrackListSection { key: "{term}", tracks: tracks.clone() }
                    }
                }
                if show("videos") && !videos.is_empty() {
                    section { class: "content-section",
                        h3 { class: "section-title", "Vídeos ({videos.len()})" }
                        TrackListSection { key: "videos-{term}", tracks: videos.clone() }
                    }
                }
                if show("albums") && !albums.is_empty() {
                    section { class: "content-section",
                        h3 { class: "section-title", "Álbuns" }
                        div { class: "playlists-grid",
                            for pl in albums {
                                PlaylistCardView { key: "{pl.id}", playlist: pl }
                            }
                        }
                    }
                }
                if show("artists") && !artists.is_empty() {
                    section { class: "content-section",
                        h3 { class: "section-title", "Artistas" }
                        div { class: "artists-grid",
                            for a in artists {
                                {
                                    let r = ArtistRef { id: a.id.clone(), name: a.name.clone() };
                                    let title = if a.id.is_empty() { format!("{} (sem perfil linkado)", a.name) } else { format!("Abrir {}", a.name) };
                                    rsx! {
                                        button {
                                            key: "{a.id}{a.name}",
                                            r#type: "button",
                                            class: "artist-result-card",
                                            disabled: a.id.is_empty(),
                                            title: "{title}",
                                            onclick: move |_| nav.open_artist(&r),
                                            CoverImage { src: a.cover.clone(), alt: a.name.clone(), class: "artist-result-thumb" }
                                            span { class: "artist-result-name", "{a.name}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if show("playlists") && !playlists.is_empty() {
                    section { class: "content-section",
                        h3 { class: "section-title", "Playlists" }
                        div { class: "playlists-grid",
                            for pl in playlists {
                                PlaylistCardView { key: "{pl.id}", playlist: pl }
                            }
                        }
                    }
                }
            }
        }
    }
}
