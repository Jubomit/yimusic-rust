use std::rc::Rc;

use dioxus::prelude::*;

use crate::components::shared::{
    play_all, AsyncState, CoverImage, EmptyState, TrackToolbar, TracksHeader, VirtualTrackList,
};
use crate::downloads::{format_bytes, should_show_empty, Downloads, QueueItem};
use crate::icons::{self, Icon};
use crate::state::{Nav, Player, Tab};
use crate::tracklist;
use crate::userdata::UserData;

fn queue_status(item: &QueueItem) -> String {
    if item.retrying {
        let secs = item.retry_in_seconds;
        let when = if secs >= 60 {
            format!("{} min", (secs as f64 / 60.0).round())
        } else {
            format!("{secs} s")
        };
        let total = if item.retry_total > 0 {
            item.retry_total
        } else {
            2
        };
        return format!(
            "Tentando de novo em {when} (tentativa {}/{total})",
            item.retry_attempt
        );
    }
    match item.status.as_str() {
        "error" if item.error.is_empty() => "Falha no download".into(),
        "error" => item.error.clone(),
        "preparing" => "Preparando stream seguro…".into(),
        "downloading" if item.expected_bytes > 0 => format!(
            "Baixando {}% ({} / {})",
            item.percent(),
            format_bytes(item.received_bytes),
            format_bytes(item.expected_bytes)
        ),
        "downloading" if item.received_bytes > 0 => {
            format!("Baixando ({})", format_bytes(item.received_bytes))
        }
        "downloading" => format!("Baixando {}%", item.percent()),
        _ => "Na fila".into(),
    }
}

fn use_online() -> Signal<bool> {
    let mut online = use_signal(|| web_sys::window().is_none_or(|w| w.navigator().on_line()));
    // Listeners removidos no unmount: com `forget()` cada visita à aba deixava
    // dois closures presos à window escrevendo em um signal já descartado.
    let listeners = use_hook(|| {
        let ls: Vec<crate::dom::Listener> = [("online", true), ("offline", false)]
            .into_iter()
            .filter_map(|(ev, val)| {
                crate::dom::Listener::window(ev, false, move |_| online.set(val))
            })
            .collect();
        Rc::new(std::cell::RefCell::new(ls))
    });
    use_drop(move || listeners.borrow_mut().clear());
    online
}

#[derive(Clone, Copy, PartialEq)]
enum Clear {
    Idle,
    Confirm,
    Busy,
}

#[component]
pub fn DownloadsView() -> Element {
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let mut nav = use_context::<Nav>();
    let dl = use_context::<Downloads>();
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());
    let mut clear = use_signal(|| Clear::Idle);
    let online = use_online();

    let state = dl.state.read().clone();
    let loading = *dl.loading.read();
    let error = dl.error.read().clone();
    let failed = error.is_some();
    let auto = *dl.auto.read();
    let total = state.tracks.len();
    // Filtrar e ordenar só quando a lista, a busca ou a ordenação mudam,
    // não a cada render da view.
    let visible = use_memo(move || {
        let s = dl.state.read();
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&s.tracks, &query()),
            &sort(),
        ))
    })();
    let (v1, v2) = (visible.clone(), visible.clone());
    let q_text = query();
    let size = format_bytes(state.total_bytes);
    let clear_state = clear();

    rsx! {
        div { class: "downloads-view animate-fade-in",
            if !online() {
                div { class: "downloads-offline-banner", role: "status",
                    Icon { svg: icons::WIFI_OFF, size: 15 }
                    span { "Sem conexão — tocando suas faixas baixadas" }
                }
            }
            if state.migration.running {
                div { class: "downloads-offline-banner", role: "status",
                    Icon { svg: icons::DOWNLOAD_CLOUD, size: 15 }
                    span { "Migrando a biblioteca de downloads para o perfil local…" }
                }
            } else if !state.migration.error.is_empty() {
                div { class: "downloads-offline-banner downloads-error-banner", role: "alert",
                    span { "Migração de downloads: {state.migration.error}" }
                }
            } else if state.migration.borrowed {
                div { class: "downloads-offline-banner", role: "status",
                    span { "Usando a biblioteca antiga até a migração terminar." }
                }
            }
            div { class: "playlist-detail-hero",
                div { class: "detail-cover-box downloads-box",
                    Icon { svg: icons::DOWNLOAD_CLOUD, size: 80, stroke_width: 1.8 }
                }
                div { class: "detail-meta",
                    span { class: "detail-type", "ARMAZENAMENTO OFFLINE DESKTOP" }
                    h1 { class: "detail-title", "Downloads Offline" }
                    p { class: "detail-desc",
                        "Músicas salvas no seu computador para ouvir sem internet, com equalizador, normalização e letras em cache."
                    }
                    DownloadsSummary {}
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            button { r#type: "button", class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Reproduzir Tudo" }
                            }
                            button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                        }
                        button {
                            r#type: "button",
                            class: if auto { "downloads-auto-toggle active" } else { "downloads-auto-toggle" },
                            "aria-pressed": "{auto}",
                            title: "Salva automaticamente no computador as músicas que você ouvir por mais de 20 segundos",
                            onclick: move |_| dl.set_auto(!auto),
                            Icon { svg: if auto { icons::CHECK } else { icons::SPARKLES }, size: 16 }
                            span { "Baixar ao ouvir" }
                        }
                        if total > 0 {
                            button {
                                r#type: "button",
                                class: "btn btn--secondary btn--lg hero-shuffle-btn",
                                onclick: move |_| clear.set(if clear_state == Clear::Confirm { Clear::Idle } else { Clear::Confirm }),
                                Icon { svg: icons::TRASH2, size: 16 }
                                span { "Limpar tudo" }
                            }
                        }
                    }
                    if clear_state != Clear::Idle {
                        div { class: "detail-dedupe-confirm", role: "alert",
                            span { "Remover todas as {total} músicas baixadas ({size}) deste computador?" }
                            button { r#type: "button", class: "btn btn--secondary am-btn", disabled: clear_state == Clear::Busy, onclick: move |_| clear.set(Clear::Idle), "Cancelar" }
                            button {
                                r#type: "button",
                                class: "btn am-btn am-btn-danger-solid",
                                disabled: clear_state == Clear::Busy,
                                onclick: move |_| {
                                    if *clear.peek() == Clear::Busy {
                                        return;
                                    }
                                    clear.set(Clear::Busy);
                                    spawn(async move {
                                        dl.clear().await;
                                        clear.set(Clear::Idle);
                                    });
                                },
                                if clear_state == Clear::Busy {
                                    Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" }
                                }
                                span { "Apagar downloads" }
                            }
                        }
                    }
                }
            }
            DownloadsQueuePanel {}
            if total > 0 {
                if let Some(err) = error.as_ref() {
                    div { class: "downloads-offline-banner downloads-error-banner", role: "alert",
                        Icon { svg: icons::ALERT_CIRCLE, size: 15 }
                        span { "{err.message}" }
                        button { r#type: "button", class: "btn btn--secondary storage-btn", onclick: move |_| dl.refresh(), "Tentar novamente" }
                    }
                }
            }
            div { class: "tracks-table-container",
                AsyncState {
                    loading: loading && total == 0 && !failed,
                    error: if total == 0 { error.clone() } else { None },
                    on_retry: Some(EventHandler::new(move |_| dl.refresh())),
                    list: true,
                    label: "Carregando downloads locais…",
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
                            title: "Nenhum download encontrado",
                            text: "Nada em “{q_text.trim()}”. Tente outro título, artista ou álbum.",
                        }
                    } else {
                        div { class: "top-tracks-table",
                            TracksHeader {}
                            VirtualTrackList { tracks: visible.clone(), queue: visible.clone() }
                        }
                    }
                } else if should_show_empty(loading, failed, total, state.queue.is_empty()) {
                    EmptyState {
                        icon: icons::DOWNLOAD_CLOUD,
                        title: "Nenhuma música baixada ainda",
                        text: "Use o menu (⋯) de qualquer música, clique em “Baixar” numa playlist ou ative “Baixar ao ouvir” acima.",
                        action: Some(("Explorar músicas".to_owned(), EventHandler::new(move |_| nav.tab.set(Tab::Explore)))),
                    }
                }
            }
        }
    }
}

#[component]
fn DownloadsSummary() -> Element {
    let dl = use_context::<Downloads>();
    let count = *dl.downloaded_count.read();
    let bytes = *dl.total_bytes.read();
    let saved = if count == 1 {
        "música salva"
    } else {
        "músicas salvas"
    };
    rsx! {
        div { class: "detail-stats", span { "{count} {saved} • {format_bytes(bytes)} ocupados" } }
    }
}

#[component]
fn DownloadsQueuePanel() -> Element {
    let dl = use_context::<Downloads>();
    let queue = dl.progress.read().clone();
    if queue.is_empty() {
        return rsx! {};
    }
    let active_jobs = queue.iter().filter(|q| q.status != "error").count();
    rsx! {
        section { class: "downloads-queue-panel", "aria-label": "Fila de downloads",
            div { class: "downloads-queue-header",
                div { class: "downloads-queue-title",
                    if active_jobs > 0 {
                        Icon { svg: icons::LOADER2, size: 15, class: "animate-spin" }
                    } else {
                        Icon { svg: icons::DOWNLOAD_CLOUD, size: 15 }
                    }
                    span { "Fila de Downloads ({queue.len()})" }
                }
                button { r#type: "button", class: "btn btn--secondary storage-btn", onclick: move |_| dl.cancel("all".into()),
                    Icon { svg: icons::X, size: 14 }
                    span { if active_jobs > 0 { "Cancelar fila" } else { "Limpar fila" } }
                }
            }
            div { class: "downloads-queue-list custom-scrollbar",
                for item in queue.iter().cloned() {
                    QueueRow { key: "{item.id}", item }
                }
            }
        }
    }
}

#[component]
fn QueueRow(item: QueueItem) -> Element {
    let dl = use_context::<Downloads>();
    let is_error = item.status == "error";
    let preparing = item.status == "preparing";
    let status = queue_status(&item);
    let pct = item.percent();
    let (retry, cancel) = (item.clone(), item.id.clone());
    rsx! {
        div { class: if is_error { "downloads-queue-item has-error" } else { "downloads-queue-item" },
            CoverImage { src: item.cover.clone(), alt: item.title.clone(), class: "downloads-queue-thumb" }
            div { class: "downloads-queue-meta",
                div { class: "downloads-queue-row-top",
                    span { class: "downloads-queue-track",
                        "{item.title} "
                        if !item.artist.is_empty() {
                            span { class: "downloads-queue-artist", "• {item.artist}" }
                        }
                    }
                    span { class: if is_error { "downloads-queue-status error" } else { "downloads-queue-status" }, "{status}" }
                }
                if !is_error {
                    div { class: "downloads-progress-track", "aria-hidden": "true",
                        if preparing {
                            div { class: "downloads-progress-fill indeterminate" }
                        } else {
                            div { class: "downloads-progress-fill", style: "width: {pct}%" }
                        }
                    }
                }
            }
            div { class: "downloads-queue-actions",
                if is_error {
                    button {
                        r#type: "button",
                        class: "icon-btn downloads-icon-btn",
                        title: "Tentar novamente",
                        "aria-label": "Tentar baixar novamente: {item.title}",
                        onclick: move |_| {
                            let t = yimusic_types::Track {
                                id: retry.id.clone(),
                                title: retry.title.clone(),
                                artist: retry.artist.clone(),
                                cover: retry.cover.clone(),
                                ..yimusic_types::Track::empty()
                            };
                            dl.download(t, false);
                        },
                        Icon { svg: icons::REFRESH_CW, size: 15 }
                    }
                }
                button {
                    r#type: "button",
                    class: "icon-btn downloads-icon-btn",
                    title: if is_error { "Remover da fila" } else { "Cancelar download" },
                    "aria-label": if is_error { "Remover download: {item.title}" } else { "Cancelar download: {item.title}" },
                    onclick: move |_| dl.cancel(cancel.clone()),
                    Icon { svg: icons::X, size: 15 }
                }
            }
        }
    }
}
