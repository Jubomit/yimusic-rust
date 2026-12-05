use std::rc::Rc;

use dioxus::prelude::*;
use yimusic_types::Track;

use crate::components::shared::{ArtistLink, CoverImage, EmptyState};
use crate::icons::{self, Icon};
use crate::state::Player;
use crate::stats::{self, browser_local};
use crate::tracklist::format_duration;
use crate::userdata::{HistoryItem, UserData};

#[component]
fn ListenChart(played: Rc<Vec<f64>>) -> Element {
    let mut days = use_signal(|| 7usize);
    let range = days();
    let series = stats::listening_by_day(&played, range, js_sys::Date::now(), browser_local);
    let total: usize = series.iter().map(|d| d.count).sum();
    let max = series.iter().map(|d| d.count).max().unwrap_or(0).max(1);
    let last = series.len().saturating_sub(1);
    let unit = if total == 1 {
        "faixa ouvida"
    } else {
        "faixas ouvidas"
    };
    rsx! {
        div { class: "history-chart",
            div { class: "history-chart-head",
                span { class: "history-chart-total", "{total} {unit} nos últimos {range} dias" }
                div { class: "history-chart-toggle", role: "group", "aria-label": "Período do gráfico",
                    for (n, label) in [(7usize, "7 dias"), (30, "30 dias")] {
                        button {
                            key: "{n}",
                            r#type: "button",
                            class: if range == n { "active" } else { "" },
                            "aria-pressed": "{range == n}",
                            onclick: move |_| days.set(n),
                            "{label}"
                        }
                    }
                }
            }
            // Telas-8: leitor de tela recebe a lista por dia; as barras são só visuais.
            ul { class: "sr-only", "aria-label": "Faixas ouvidas por dia nos últimos {range} dias, total de {total}",
                for (i, d) in series.iter().enumerate() {
                    li { key: "sr-{i}", "{d.label}: {d.count}" }
                }
            }
            div { class: "history-chart-bars", "aria-hidden": "true",
                for (i, d) in series.into_iter().enumerate() {
                    {
                        let height = (d.count as f64 / max as f64 * 100.0).round();
                        let what = if d.count == 1 { "faixa" } else { "faixas" };
                        rsx! {
                            div { key: "d-{i}", class: "history-chart-col", title: "{d.label}: {d.count} {what}",
                                div { class: "history-chart-track", "aria-hidden": "true",
                                    div {
                                        class: "history-chart-bar",
                                        "data-empty": if d.count == 0 { "true" },
                                        style: "height: {height}%;",
                                    }
                                }
                                if range == 7 || i % 5 == 0 || i == last {
                                    span { class: "history-chart-label", "aria-hidden": "true", "{d.label}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn HistoryRow(item: HistoryItem, index: usize, queue: Rc<Vec<Track>>) -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let t1 = item.track.clone();
    let id = item.track.id.clone();
    let when = stats::format_played_at(item.played_at, js_sys::Date::now(), browser_local);
    let label = format!("Reproduzir {} de {}", item.track.title, item.track.artist);
    rsx! {
        div {
            class: "top-track-row",
            button {
                r#type: "button",
                class: "track-row-hit",
                "aria-label": "{label}",
                onclick: move |_| player.play_track(&t1, &queue),
            }
            span { class: "rank-num", "{index + 1}" }
            CoverImage { src: item.track.cover.clone(), alt: item.track.title.clone(), class: "track-row-thumb" }
            div { class: "track-row-meta",
                span { class: "track-row-title", span { class: "track-row-title-text", "{item.track.title}" } }
                ArtistLink { track: item.track.clone(), class: "track-row-artist" }
            }
            span { class: "history-row-when", "{when}" }
            span { class: "track-row-plays", "{format_duration(item.track.duration)}" }
            span { class: "track-row-actions",
                button {
                    class: "icon-btn track-row-like-btn",
                    title: "Remover do histórico",
                    "aria-label": "Remover {item.track.title} do histórico",
                    onclick: move |e| {
                        e.stop_propagation();
                        data.remove_from_history(&id);
                    },
                    Icon { svg: icons::TRASH2, size: 16 }
                }
            }
        }
    }
}

#[component]
pub fn HistoryView() -> Element {
    let data = use_context::<UserData>();
    let mut confirm_clear = use_signal(|| false);
    let history = data.history.read().clone();
    let mut ordered = history.clone();
    ordered.sort_by(|a, b| b.played_at.total_cmp(&a.played_at));
    let played: Rc<Vec<f64>> = Rc::new(history.iter().map(|h| h.played_at).collect());
    let streak = stats::listening_streak(&played, js_sys::Date::now(), browser_local);
    let queue: Rc<Vec<Track>> = Rc::new(ordered.iter().map(|h| h.track.clone()).collect());
    let n = history.len();
    let count = format!("Você • {n} {}", if n == 1 { "faixa" } else { "faixas" });
    let streak_text = format!("{streak} {}", if streak == 1 { "dia" } else { "dias" });

    rsx! {
        div { class: "history-view animate-fade-in",
            div { class: "playlist-detail-hero",
                div { class: "detail-cover-box history-box",
                    Icon { svg: icons::HISTORY, size: 80, stroke_width: 1.8 }
                }
                div { class: "detail-meta",
                    span { class: "detail-type", "HISTÓRICO LOCAL DE REPRODUÇÃO" }
                    h1 { class: "detail-title", "Histórico" }
                    p { class: "detail-desc", "As últimas músicas que você ouviu neste computador (até 100 faixas, salvas só aqui)." }
                    div { class: "detail-stats",
                        span { "{count}" }
                        if streak > 0 {
                            span { class: "history-streak", title: "Dias seguidos com pelo menos 1 música ouvida",
                                Icon { svg: icons::FLAME, size: 14 }
                                "{streak_text}"
                            }
                        }
                    }
                    if n > 0 {
                        div { class: "detail-actions-row",
                            button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| confirm_clear.toggle(),
                                Icon { svg: icons::TRASH2, size: 16 }
                                span { "Limpar histórico" }
                            }
                        }
                    }
                    if confirm_clear() && n > 0 {
                        div { class: "detail-dedupe-confirm", role: "alert",
                            span { "Apagar todas as {n} faixas do histórico deste computador?" }
                            button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| confirm_clear.set(false), "Cancelar" }
                            button {
                                r#type: "button",
                                class: "btn am-btn am-btn-danger-solid",
                                onclick: move |_| {
                                    data.clear_history();
                                    confirm_clear.set(false);
                                },
                                "Apagar histórico"
                            }
                        }
                    }
                }
            }
            div { class: "tracks-table-container",
                if n == 0 {
                    EmptyState {
                        icon: icons::HISTORY,
                        title: "Nenhuma música no histórico ainda",
                        text: "Toque uma música e ela aparece aqui com o dia e a hora em que foi ouvida.",
                    }
                } else {
                    ListenChart { played }
                    div { class: "top-tracks-table",
                        div { class: "tracks-table-header",
                            span { class: "th-num", "#" }
                            span { class: "th-cover" }
                            span { class: "th-title", "TÍTULO" }
                            span { class: "th-album", "OUVIDA EM" }
                            span { class: "th-time" }
                            span { class: "th-action" }
                        }
                        for (i, item) in ordered.into_iter().enumerate() {
                            HistoryRow { key: "{item.track.id}", item, index: i, queue: queue.clone() }
                        }
                    }
                }
            }
        }
    }
}
