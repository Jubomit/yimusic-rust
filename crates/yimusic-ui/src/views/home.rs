use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{HomeData, SearchResult, Section, Track};

use crate::cache::use_ytm;
use crate::components::motion::{CoverSwap, Disc};
use crate::components::shared::{play_all, AsyncState, EmptyState, PlaylistCardView, TrackCard};
use crate::components::trackmenu::TrackMenuCtx;
use crate::icons::{self, Icon};
use crate::local::Local;
use crate::state::{format_time, Nav, Player, Tab};
use crate::tracklist::normalize;
use crate::userdata::UserData;

const COVERS_TITLE: &str = "covers e remixes";
const RECOMMENDED_FALLBACK_TITLE: &str = "Músicas recomendadas";
const RECOMMENDED_COLLAPSED: usize = 24;
const LISTEN_AGAIN_COLLAPSED: usize = 6;

fn is_recommended(title: &str) -> bool {
    normalize(title).contains("recomendad")
}

fn is_title(s: &Section, title: &str) -> bool {
    normalize(&s.title).trim() == title
}

fn collapsed_limit(title: &str) -> usize {
    if is_recommended(title) {
        RECOMMENDED_COLLAPSED
    } else if normalize(title).trim() == "ouvir de novo" {
        LISTEN_AGAIN_COLLAPSED
    } else {
        0
    }
}

fn dedupe_tracks(list: impl IntoIterator<Item = Track>) -> Vec<Track> {
    let mut seen = HashSet::new();
    list.into_iter()
        .filter(|t| seen.insert(t.id.clone()))
        .collect()
}

fn merge_covers_into_recommended(sections: &[Section]) -> Vec<Section> {
    let Some(covers_at) = sections.iter().position(|s| is_title(s, COVERS_TITLE)) else {
        return sections.to_vec();
    };
    let covers = &sections[covers_at];
    let rec_at = sections.iter().position(|s| is_recommended(&s.title));
    let merged = match rec_at {
        Some(i) => {
            let rec = &sections[i];
            let mut seen = HashSet::new();
            Section {
                title: rec.title.clone(),
                tracks: dedupe_tracks(rec.tracks.iter().chain(&covers.tracks).cloned()),
                playlists: rec
                    .playlists
                    .iter()
                    .chain(&covers.playlists)
                    .filter(|p| seen.insert(p.id.clone()))
                    .cloned()
                    .collect(),
            }
        }
        None => Section {
            title: RECOMMENDED_FALLBACK_TITLE.into(),
            ..covers.clone()
        },
    };
    let rest: Vec<Section> = sections
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != rec_at)
        .map(|(i, s)| {
            if i == covers_at {
                merged.clone()
            } else {
                s.clone()
            }
        })
        .collect();
    place_below_playlists(rest, &merged)
}

fn place_below_playlists(sections: Vec<Section>, recommended: &Section) -> Vec<Section> {
    if !sections.iter().any(|s| is_title(s, "ouvir de novo")) {
        return sections;
    }
    let mut rest: Vec<Section> = sections.into_iter().filter(|s| s != recommended).collect();
    let base = rest
        .iter()
        .position(|s| is_title(s, "ouvir de novo"))
        .unwrap_or(0);
    let mut at = base + 1;
    while at < rest.len() && rest[at].tracks.is_empty() && !rest[at].playlists.is_empty() {
        at += 1;
    }
    rest.insert(at, recommended.clone());
    rest
}

fn mood_query(mood: &str) -> Option<&'static str> {
    Some(match mood {
        "workout" => "músicas para treinar academia",
        "focus" => "músicas para foco e estudo",
        "chill" => "músicas para relaxar",
        "commute" => "músicas para viajar na estrada",
        "party" => "músicas para festa animadas",
        _ => return None,
    })
}

#[component]
fn HomeHero(all: Rc<Vec<Track>>) -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let menu = use_context::<TrackMenuCtx>();
    let paused_at = use_memo(move || {
        if *player.playing.read() {
            0
        } else {
            *player.current_time.read() as u32
        }
    });
    let current = player.current.read().clone();
    let resuming = !current.id.is_empty();
    let Some(track) = resuming.then_some(current).or_else(|| all.first().cloned()) else {
        return rsx! { h1 { class: "hero-title", "Início" } };
    };
    let playing = resuming && *player.playing.read();
    let spin = *player.cover_spin.read();
    let video = *player.video_open.read();
    let first = use_hook(|| track.id.clone());
    let title_class = if first == track.id {
        "hero-title"
    } else {
        "hero-title swap-text"
    };
    let liked = data.is_liked(&track.id);
    let heart_fill = if liked { "currentColor" } else { "none" };
    let (lead, action) = match (resuming, playing, paused_at()) {
        (true, true, _) => ("Tocando agora".to_owned(), "Pausar"),
        (true, false, at) if at > 0 => (
            format!("Continue de onde parou, em {}", format_time(f64::from(at))),
            "Continuar",
        ),
        (true, false, _) => ("Pronta para tocar".to_owned(), "Tocar"),
        _ => ("Comece por aqui".to_owned(), "Tocar"),
    };
    let credit = if track.album.is_empty() {
        track.artist.clone()
    } else {
        format!("{}, do álbum {}", track.artist, track.album)
    };
    let color = if track.secondary_color.is_empty() {
        String::new()
    } else {
        format!("--track-color: {};", track.secondary_color)
    };
    let (play, like, more, list, shuffled) = (
        track.clone(),
        track.clone(),
        track.clone(),
        all.clone(),
        all.clone(),
    );
    let mut start = move || {
        if resuming {
            player.toggle_play();
        } else {
            player.play_track(&play, &list);
        }
    };

    rsx! {
        section { class: "home-hero", style: "{color}",
            button {
                r#type: "button",
                class: "sleeve",
                "aria-label": "Abrir Tocando agora",
                disabled: !resuming || video,
                onclick: move |_| player.show_now_playing.set(true),
                Disc { spinning: spin, playing }
                CoverSwap { id: track.id.clone(), src: track.cover.clone(), alt: track.title.clone(), class: "sleeve-cover" }
            }
            div { class: "home-hero-text",
                p { class: "home-hero-lead", "{lead}" }
                for id in [track.id.clone()] {
                    h1 { key: "{id}", class: title_class, title: "{track.title}", "{track.title}" }
                }
                p { class: "home-hero-credit", "{credit}" }
                div { class: "hero-actions",
                    button { r#type: "button", class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| start(),
                        Icon { svg: if playing { icons::PAUSE } else { icons::PLAY }, size: 20, fill: "currentColor", stroke_width: if playing { 3.0 } else { 0.0 } }
                        span { "{action}" }
                    }
                    if *player.connected.read() {
                    button {
                        r#type: "button",
                        class: "btn btn--secondary btn--lg hero-shuffle-btn",
                        title: "Toca em ordem aleatória as músicas desta tela",
                        disabled: all.is_empty(),
                        onclick: move |_| play_all(player, data, &shuffled, true),
                        Icon { svg: icons::SHUFFLE, size: 18 }
                        span { "Aleatório" }
                    }
                    }
                    button {
                        r#type: "button",
                        class: if liked { "icon-btn hero-icon-btn liked" } else { "icon-btn hero-icon-btn" },
                        title: if liked { "Remover dos favoritos" } else { "Favoritar" },
                        "aria-label": if liked { "Remover {track.title} dos favoritos" } else { "Favoritar {track.title}" },
                        "aria-pressed": "{liked}",
                        onclick: move |_| data.toggle_like(&like),
                        Icon { svg: icons::HEART, size: 22, fill: heart_fill }
                    }
                    button {
                        r#type: "button",
                        class: "icon-btn hero-icon-btn",
                        title: "Mais ações",
                        "aria-label": "Mais ações: {track.title}",
                        "aria-haspopup": "menu",
                        onclick: move |e| menu.open_at(&more, &e, None),
                        Icon { svg: icons::ELLIPSIS, size: 22 }
                    }
                }
            }
        }
    }
}

fn listen_again(history: &[Track], library: &[Track], current: &str) -> Vec<Track> {
    dedupe_tracks(history.iter().chain(library).cloned())
        .into_iter()
        .filter(|t| t.id != current)
        .take(LISTEN_AGAIN_COLLAPSED)
        .collect()
}

#[component]
pub fn LocalHome() -> Element {
    let mut nav = use_context::<Nav>();
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let local = use_context::<Local>();
    let library = local.tracks.read().clone();
    let current = player.current.read().id.clone();
    let history: Vec<Track> = data
        .history
        .read()
        .iter()
        .map(|h| h.track.clone())
        .collect();
    let heard = history.iter().any(|t| t.id != current);
    let again = Rc::new(listen_again(&history, &library, &current));
    if library.is_empty() && history.is_empty() && current.is_empty() {
        if *local.loading.read() {
            return rsx! { div { "aria-busy": "true" } };
        }
        return rsx! {
            div { class: "home-view",
                h1 { class: "hero-title", "Suas músicas começam aqui" }
                p { class: "home-hero-credit", "Escolha a pasta onde elas estão. Os arquivos ficam no lugar." }
                div { class: "hero-actions",
                    button {
                        r#type: "button",
                        class: "btn btn--primary btn--lg hero-play-btn",
                        id: "btn-first-folder",
                        disabled: *local.busy.read(),
                        onclick: move |_| {
                            nav.open_computer_library();
                            local.add(true);
                        },
                        Icon { svg: icons::PLUS, size: 20 }
                        span { "Adicionar pasta" }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "home-view",
            HomeHero { all: library.clone() }
            if !again.is_empty() {
                section { class: "content-section",
                    div { class: "section-header",
                        h2 { class: "section-title", if heard { "Ouvir de novo" } else { "Da sua biblioteca" } }
                        button {
                            r#type: "button",
                            class: "btn section-more-btn",
                            onclick: move |_| if heard { nav.tab.set(Tab::History) } else { nav.open_computer_library() },
                            "Ver tudo"
                        }
                    }
                    div { class: "quick-picks-grid as-covers",
                        for t in again.iter().cloned() {
                            TrackCard { key: "{t.id}", track: t, queue: again.clone() }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn HomeView() -> Element {
    let nav = use_context::<Nav>();
    let mood = nav.mood.read().clone();
    let mood_q = mood_query(&mood);
    let feed = use_ytm::<HomeData>(
        mood_q.is_none().then(|| "home".into()),
        "ytm_home",
        json!({}),
    );
    let mood_res = use_ytm::<SearchResult>(
        mood_q.map(|q| format!("search:{q}")),
        "ytm_search",
        json!({ "query": mood_q.unwrap_or("") }),
    );
    let mut expanded = use_signal(HashMap::<String, bool>::new);

    let sections: Vec<Section> = match mood_q {
        Some(_) => vec![Section {
            title: "Para o seu momento".into(),
            tracks: mood_res
                .data
                .as_ref()
                .map(|d| d.tracks.clone())
                .unwrap_or_default(),
            playlists: mood_res
                .data
                .as_ref()
                .map(|d| d.playlists.clone())
                .unwrap_or_default(),
        }],
        None => feed
            .data
            .as_ref()
            .map(|d| merge_covers_into_recommended(&d.sections))
            .unwrap_or_default(),
    };
    let (loading, error, reload) = match mood_q {
        Some(_) => (mood_res.loading, mood_res.error.clone(), mood_res.reload),
        None => (feed.loading, feed.error.clone(), feed.reload),
    };
    let all = Rc::new(dedupe_tracks(
        sections.iter().flat_map(|s| s.tracks.iter().cloned()),
    ));
    let show_empty = !loading && error.is_none() && sections.is_empty();
    let library = use_context::<Local>().tracks.read().clone();
    let on_disk: Vec<Track> = library
        .iter()
        .take(LISTEN_AGAIN_COLLAPSED)
        .cloned()
        .collect();
    let lead = if all.is_empty() { library.clone() } else { all };

    rsx! {
        div { class: "home-view",
            HomeHero { all: lead }
            AsyncState { loading, error, on_retry: move |_| reload.run() }
            if show_empty {
                EmptyState {
                    icon: icons::MUSIC,
                    title: "Nada para mostrar por aqui ainda",
                    text: "Toque algumas músicas e o YouTube Music monta recomendações para você.",
                }
            }
            for (i, section) in sections.into_iter().enumerate() {
                {
                    let limit = if mood_q.is_some() { 0 } else { collapsed_limit(&section.title) };
                    let as_covers = limit == LISTEN_AGAIN_COLLAPSED;
                    let can_collapse = limit > 0 && section.tracks.len() > limit;
                    let open = expanded.read().get(&section.title).copied().unwrap_or(false);
                    let shown: Vec<Track> = if can_collapse && !open {
                        section.tracks[..limit].to_vec()
                    } else {
                        section.tracks.clone()
                    };
                    let queue = Rc::new(section.tracks.clone());
                    let title = section.title.clone();
                    let more = section.tracks.len().saturating_sub(limit);
                    rsx! {
                        section { key: "{i}-{section.title}", class: "content-section",
                            div { class: "section-header",
                                h2 { class: "section-title", "{section.title}" }
                                if can_collapse {
                                    button {
                                        r#type: "button",
                                        class: "btn section-more-btn",
                                        "aria-expanded": "{open}",
                                        onclick: move |_| {
                                            expanded.write().insert(title.clone(), !open);
                                        },
                                        if open { "Ver menos" } else { "Ver mais {more}" }
                                    }
                                }
                            }
                            if !shown.is_empty() {
                                div { class: if as_covers { "quick-picks-grid as-covers" } else { "quick-picks-grid" },
                                    for t in shown {
                                        TrackCard { key: "{t.id}", track: t.clone(), queue: queue.clone() }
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
            if !on_disk.is_empty() && mood_q.is_none() {
                section { class: "content-section",
                    div { class: "section-header",
                        h2 { class: "section-title", "No seu computador" }
                        button { r#type: "button", class: "btn section-more-btn", onclick: move |_| nav.open_computer_library(), "Ver tudo" }
                    }
                    div { class: "quick-picks-grid as-covers",
                        for t in on_disk {
                            TrackCard { key: "{t.id}", track: t, queue: library.clone() }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yimusic_types::PlaylistCard;

    fn sec(title: &str, tracks: &[&str], playlists: &[&str]) -> Section {
        Section {
            title: title.into(),
            tracks: tracks
                .iter()
                .map(|id| Track {
                    id: (*id).into(),
                    ..Track::default()
                })
                .collect(),
            playlists: playlists
                .iter()
                .map(|id| PlaylistCard {
                    id: (*id).into(),
                    ..PlaylistCard::default()
                })
                .collect(),
        }
    }

    #[test]
    fn listen_again_skips_current_and_fills_from_library() {
        let t = |id: &str| Track {
            id: id.into(),
            ..Track::default()
        };
        let out = listen_again(&[t("a"), t("b"), t("a")], &[t("b"), t("c")], "a");
        let ids: Vec<&str> = out.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn covers_merge_into_recommended_below_playlists() {
        let feed = vec![
            sec("Ouvir de novo", &["a"], &[]),
            sec("Vídeos de música recomendados", &["b", "c"], &[]),
            sec("Mixes", &[], &["p1"]),
            sec("Covers e remixes", &["c", "d"], &["p2"]),
            sec("Outra", &["e"], &[]),
        ];
        let out = merge_covers_into_recommended(&feed);
        let titles: Vec<&str> = out.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Ouvir de novo",
                "Mixes",
                "Vídeos de música recomendados",
                "Outra"
            ]
        );
        let rec = &out[2];
        assert_eq!(
            rec.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["b", "c", "d"]
        );
        assert_eq!(rec.playlists.len(), 1);
    }

    #[test]
    fn covers_alone_become_recommended() {
        let out = merge_covers_into_recommended(&[sec("Covers e remixes", &["x"], &[])]);
        assert_eq!(out[0].title, RECOMMENDED_FALLBACK_TITLE);
        assert_eq!(collapsed_limit("Ouvir de novo"), LISTEN_AGAIN_COLLAPSED);
        assert_eq!(
            collapsed_limit("Vídeos de música recomendados"),
            RECOMMENDED_COLLAPSED
        );
        assert_eq!(collapsed_limit("Outra"), 0);
    }
}
