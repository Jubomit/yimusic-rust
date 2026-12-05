use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::{HomeData, SearchResult, Section, Track};

use crate::cache::use_ytm;
use crate::components::shared::{
    play_all, AsyncState, CoverImage, EmptyState, PlaylistCardView, TrackCard,
};
use crate::icons::{self, Icon};
use crate::state::{Nav, Player};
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
pub fn HomeView() -> Element {
    let nav = use_context::<Nav>();
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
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
    let hero: Vec<Track> = all.iter().take(3).cloned().collect();
    let (a1, a2) = (all.clone(), all.clone());
    let empty = all.is_empty();
    let show_empty = !loading && error.is_none() && sections.is_empty();

    rsx! {
        div { class: "home-view animate-fade-in",
            section { class: "hero-banner glass-panel",
                div { class: "hero-content",
                    div { class: "hero-pill",
                        Icon { svg: icons::SPARKLES, size: 14 }
                        span { "YOUTUBE MUSIC" }
                    }
                    h1 { class: "hero-title", "Seu Início" }
                    p { class: "hero-desc", "Recomendações reais da sua conta do YouTube Music, direto no desktop." }
                    div { class: "hero-actions",
                        button { class: "btn btn--primary btn--lg hero-play-btn", disabled: empty, onclick: move |_| play_all(player, data, &a1, false),
                            Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                            span { "Tocar Tudo" }
                        }
                        button { class: "btn btn--secondary btn--lg hero-shuffle-btn", disabled: empty, onclick: move |_| play_all(player, data, &a2, true),
                            Icon { svg: icons::SHUFFLE, size: 18 }
                            span { "Aleatório" }
                        }
                    }
                }
                div { class: "hero-artwork-preview",
                    for (i, t) in hero.into_iter().enumerate() {
                        div { key: "{t.id}", class: "hero-art-card art-{i + 1}",
                            CoverImage { src: t.cover.clone(), alt: t.title.clone(), class: "hero-art-img" }
                        }
                    }
                }
            }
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
                                        class: "btn btn--secondary section-more-btn",
                                        "aria-expanded": "{open}",
                                        onclick: move |_| {
                                            expanded.write().insert(title.clone(), !open);
                                        },
                                        if open { "Ver menos" } else { "Ver mais ({more})" }
                                    }
                                }
                            }
                            if !shown.is_empty() {
                                div { class: "quick-picks-grid",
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
