use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::SearchResult;

use crate::cache::use_ytm;
use crate::components::shared::{AsyncState, EmptyState, PlaylistCardView, TrackListSection};
use crate::dom;
use crate::icons::{self, Icon};

/// (nome, busca, modificador de classe com o gradiente do gênero em views.css)
const GENRES: [(&str, &str, &str); 8] = [
    ("Hip-Hop & Trap", "hip hop trap", "genre-hiphop"),
    ("Pop Internacional", "pop internacional hits", "genre-pop"),
    (
        "Eletrônica & Synthwave",
        "eletrônica synthwave",
        "genre-eletronica",
    ),
    ("Rock & Alternativo", "rock alternativo", "genre-rock"),
    ("R&B & Neo-Soul", "r&b neo soul", "genre-rnb"),
    ("Lo-Fi & Foco", "lofi para focar", "genre-lofi"),
    ("Sertanejo & Brasil", "sertanejo hits", "genre-sertanejo"),
    ("Phonk & Cyberpunk", "phonk", "genre-phonk"),
];

const QUICK: [(&str, &str, &str, &str, &str); 3] = [
    (
        "Top Paradas",
        "Músicas mais tocadas do momento",
        "top músicas mais tocadas brasil",
        icons::TRENDING_UP,
        "text-red-500",
    ),
    (
        "Lançamentos",
        "Novos singles em destaque",
        "lançamentos músicas novas",
        icons::SPARKLES,
        "text-yellow-400",
    ),
    (
        "Em Alta",
        "Os hits mais populares agora",
        "hits virais do momento",
        icons::FLAME,
        "text-orange-500",
    ),
];

const RESULTS_ID: &str = "explore-results";

#[component]
pub fn ExploreView() -> Element {
    let mut selected = use_signal(|| (QUICK[0].0, QUICK[0].2));
    let (sel_title, sel_query) = selected();
    let mut choose = move |title: &'static str, query: &'static str| {
        selected.set((title, query));
        spawn(async move {
            dom::sleep_ms(0).await;
            if let Some(el) = dom::element_by_id(RESULTS_ID) {
                dom::scroll_into_view_smooth(&el);
            }
        });
    };
    let q = use_ytm::<SearchResult>(
        Some(format!("search:{sel_query}")),
        "ytm_search",
        json!({ "query": sel_query }),
    );
    let tracks = Rc::new(
        q.data
            .as_ref()
            .map(|d| d.tracks.clone())
            .unwrap_or_default(),
    );
    let playlists = q
        .data
        .as_ref()
        .map(|d| d.playlists.clone())
        .unwrap_or_default();
    let reload = q.reload;

    rsx! {
        div { class: "explore-view animate-fade-in",
            div { class: "explore-header-row",
                div {
                    span { class: "section-subtitle", "DESCOBRIR O QUE HÁ DE NOVO" }
                    h1 { class: "section-title", "Explorar & Paradas" }
                }
            }
            div { class: "explore-quick-buttons",
                for (title, desc, query, svg, color) in QUICK {
                    div {
                        key: "{title}",
                        class: if sel_query == query { "explore-btn-card is-selected" } else { "explore-btn-card" },
                        role: "button",
                        tabindex: "0",
                        "aria-pressed": "{sel_query == query}",
                        onclick: move |_| choose(title, query),
                        onkeydown: move |e| {
                            if dom::press_key(&e) {
                                choose(title, query);
                            }
                        },
                        Icon { svg, size: 24, class: color }
                        div {
                            h4 { "{title}" }
                            p { "{desc}" }
                        }
                    }
                }
            }
            section { class: "content-section", id: "explore-genres",
                h2 { class: "section-title", "Humores e Gêneros Musicais" }
                div { class: "genres-grid",
                    for (name, query, genre_class) in GENRES {
                        div {
                            key: "{name}",
                            class: if sel_query == query { "genre-card {genre_class} is-selected" } else { "genre-card {genre_class}" },
                            role: "button",
                            tabindex: "0",
                            "aria-pressed": "{sel_query == query}",
                            onclick: move |_| choose(name, query),
                            onkeydown: move |e| {
                                if dom::press_key(&e) {
                                    choose(name, query);
                                }
                            },
                            div { class: "genre-content", h3 { class: "genre-title", "{name}" } }
                            div { class: "genre-vinyl-deco", Icon { svg: icons::DISC, size: 64, class: "opacity-20" } }
                        }
                    }
                }
            }
            section { class: "content-section", id: RESULTS_ID,
                h2 { class: "section-title", "{sel_title}" }
                AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| reload.run() }
                if !q.loading && q.error.is_none() && tracks.is_empty() && playlists.is_empty() {
                    EmptyState {
                        icon: icons::SEARCH_X,
                        title: "Nada encontrado em “{sel_title}”",
                        text: "O YouTube Music não retornou músicas nem playlists para este gênero agora.",
                        action: Some(("Escolher outro gênero".to_owned(), EventHandler::new(move |_| {
                            if let Some(el) = dom::element_by_id("explore-genres") {
                                dom::scroll_into_view_smooth(&el);
                            }
                        }))),
                    }
                }
                TrackListSection { key: "{sel_query}", tracks }
                if !playlists.is_empty() {
                    div { class: "playlists-grid explore-playlists-grid",
                        for pl in playlists {
                            PlaylistCardView { key: "{pl.id}", playlist: pl }
                        }
                    }
                }
            }
        }
    }
}
