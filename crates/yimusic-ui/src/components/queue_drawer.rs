use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::Track;

use crate::bridge;
use crate::cache;
use crate::components::shared::{ArtistLink, CoverImage, EmptyState};
use crate::components::trackmenu::{edit_error_text, TrackMenuCtx};
use crate::dom::{self, ModalA11y};
use crate::icons::{self, Icon};
use crate::state::Player;
use crate::toast::{Kind, Toasts};
use crate::tracklist::format_duration;

const DIALOG_ID: &str = "queue-dialog";
const MAX_SAVED_QUEUE_TRACKS: usize = 200;

#[component]
fn QueueRow(
    track: Track,
    idx: usize,
    min_idx: usize,
    max_idx: usize,
    queue: Rc<Vec<Track>>,
    drag: Signal<Option<usize>>,
    over: Signal<Option<usize>>,
) -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let menu = use_context::<TrackMenuCtx>();
    let (mut drag, mut over) = (drag, over);
    let dragging = drag() == Some(idx);
    let drag_over = over() == Some(idx) && drag().is_some_and(|d| d != idx);
    let mut class = "queue-item".to_owned();
    if dragging {
        class.push_str(" is-dragging");
    }
    if drag_over {
        class.push_str(" is-drag-over");
    }
    let (t1, t2, t3) = (track.clone(), track.clone(), track.clone());
    let (q1, q2) = (queue.clone(), queue.clone());
    rsx! {
        div {
            class: "{class}",
            draggable: "true",
            role: "button",
            tabindex: "0",
            ondragstart: move |_| drag.set(Some(idx)),
            ondragover: move |e| {
                e.prevent_default();
                if over() != Some(idx) {
                    over.set(Some(idx));
                }
            },
            ondragleave: move |_| {
                if over() == Some(idx) {
                    over.set(None);
                }
            },
            ondrop: move |e| {
                e.prevent_default();
                let from = drag();
                drag.set(None);
                over.set(None);
                if let Some(from) = from.filter(|f| *f != idx) {
                    player.move_queue_item(from, idx);
                }
            },
            ondragend: move |_| {
                drag.set(None);
                over.set(None);
            },
            onclick: move |_| player.play_track(&t1, &q1),
            onkeydown: move |e| {
                if dom::press_key(&e) {
                    player.play_track(&t2, &q2);
                }
            },
            oncontextmenu: move |e| menu.open_at(&t3, &e, None),
            span { class: "queue-grip", "aria-hidden": "true", title: "Arraste para reordenar", Icon { svg: icons::GRIP_VERTICAL, size: 14 } }
            div { class: "queue-item-thumb",
                CoverImage { src: track.cover.clone(), alt: track.title.clone() }
                button { r#type: "button", class: "queue-play-hover", tabindex: "-1", "aria-hidden": "true",
                    Icon { svg: icons::PLAY, size: 14, fill: "currentColor" }
                }
            }
            div { class: "queue-item-info",
                span { class: "queue-item-title", "{track.title}" }
                ArtistLink { track: track.clone(), class: "queue-item-artist" }
            }
            span { class: "queue-item-time", "{format_duration(track.duration)}" }
            div { class: "queue-item-actions", onclick: move |e| e.stop_propagation(),
                button {
                    r#type: "button",
                    class: "queue-act-btn",
                    title: "Mover para cima",
                    "aria-label": "Mover {track.title} para cima",
                    disabled: idx <= min_idx,
                    onclick: move |_| player.move_queue_item(idx, idx - 1),
                    Icon { svg: icons::CHEVRON_UP, size: 14 }
                }
                button {
                    r#type: "button",
                    class: "queue-act-btn",
                    title: "Mover para baixo",
                    "aria-label": "Mover {track.title} para baixo",
                    disabled: idx >= max_idx,
                    onclick: move |_| player.move_queue_item(idx, idx + 1),
                    Icon { svg: icons::CHEVRON_DOWN, size: 14 }
                }
                button {
                    r#type: "button",
                    class: "queue-act-btn danger",
                    title: "Remover da fila",
                    "aria-label": "Remover {track.title} da fila",
                    onclick: move |e| {
                        e.stop_propagation();
                        if let Some((t, at, n)) = player.remove_from_queue(idx) {
                            toasts.show_action("Removida da fila", Kind::Info, "Desfazer", move || {
                                let mut p = player;
                                p.restore_queue_item(t.clone(), at, n.clone());
                            });
                        }
                    },
                    Icon { svg: icons::TRASH2, size: 14 }
                }
            }
        }
    }
}

#[component]
pub fn QueueDrawer() -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let menu = use_context::<TrackMenuCtx>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut show_previous = use_signal(|| false);
    let drag = use_signal(|| None::<usize>);
    let over = use_signal(|| None::<usize>);
    let mut save_open = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let queue = Rc::new(player.queue.read().clone());
    let index = *player.index.read();
    let current = player.current.read().clone();
    let playing = *player.playing.read();
    let n = queue.len();
    let previous: Vec<(usize, Track)> = queue
        .iter()
        .cloned()
        .enumerate()
        .filter(|(i, _)| *i < index)
        .collect();
    let upcoming: Vec<(usize, Track)> = queue
        .iter()
        .cloned()
        .enumerate()
        .filter(|(i, _)| *i > index)
        .collect();
    let count = format!("{n} {}", if n == 1 { "faixa" } else { "faixas" });
    let up_label = if upcoming.is_empty() {
        "A SEGUIR".to_owned()
    } else {
        format!("A SEGUIR ({})", upcoming.len())
    };
    let ids: Vec<String> = queue
        .iter()
        .map(|t| t.id.clone())
        .filter(|i| !i.is_empty())
        .collect();
    let cur_t = current.clone();
    let mut close = move || player.show_queue.set(false);

    rsx! {
        div { class: "queue-drawer-backdrop", onclick: move |_| close(),
            aside {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Fila de reprodução",
                class: "queue-drawer glass-panel",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || player.show_queue.set(false)))),
                div { class: "queue-header",
                    div { class: "queue-header-title",
                        Icon { svg: icons::DISC3, size: 18 }
                        h3 { "Fila de Reprodução" }
                        span { class: "queue-count-badge", "{count}" }
                    }
                    button { r#type: "button", class: "queue-close-btn", title: "Fechar Fila", "aria-label": "Fechar Fila", onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                if n > 0 {
                    div { class: "queue-toolbar",
                        button {
                            r#type: "button",
                            class: if save_open() { "queue-tool-chip active" } else { "queue-tool-chip" },
                            "aria-expanded": "{save_open()}",
                            onclick: move |_| {
                                if !save_open() && title.peek().is_empty() {
                                    let d = js_sys::Date::new_0();
                                    title.set(format!("Fila • {:02}/{:02}/{}", d.get_date(), d.get_month() + 1, d.get_full_year()));
                                }
                                save_open.toggle();
                            },
                            Icon { svg: icons::LIST_PLUS, size: 14 }
                            span { "Salvar como playlist" }
                        }
                        button {
                            r#type: "button",
                            class: "queue-tool-chip",
                            disabled: n <= 1,
                            title: "Embaralha as próximas faixas mantendo a atual no lugar",
                            onclick: move |_| player.shuffle_queue(),
                            Icon { svg: icons::SHUFFLE, size: 14 }
                            span { "Embaralhar" }
                        }
                        button {
                            r#type: "button",
                            class: "queue-tool-chip",
                            disabled: n <= 1,
                            title: "Remove todas as outras faixas mantendo a atual",
                            onclick: move |_| {
                                if let Some(snap) = player.clear_queue() {
                                    toasts.show_action("Fila limpa", Kind::Info, "Desfazer", move || {
                                        let mut p = player;
                                        p.restore_full_queue(snap.clone());
                                    });
                                }
                            },
                            Icon { svg: icons::TRASH2, size: 14 }
                            span { "Limpar fila" }
                        }
                    }
                }
                if save_open() {
                    form {
                        class: "queue-save-form",
                        "data-no-media-keys": "true",
                        onsubmit: move |e| {
                            e.prevent_default();
                            let t = title.peek().trim().to_owned();
                            let take: Vec<String> = ids.iter().take(MAX_SAVED_QUEUE_TRACKS).cloned().collect();
                            if t.is_empty() || take.is_empty() || *saving.peek() {
                                return;
                            }
                            saving.set(true);
                            let total = ids.len();
                            spawn(async move {
                                match bridge::invoke::<_, String>("ytm_playlist_create", &json!({ "title": t, "videoIds": take })).await {
                                    Ok(_) => {
                                        cache::invalidate("library");
                                        save_open.set(false);
                                        title.set(String::new());
                                        toasts.show(
                                            if total > take.len() {
                                                format!("Playlist “{t}” salva com as primeiras {} de {total} faixas da fila", take.len())
                                            } else {
                                                format!("Playlist “{t}” salva na biblioteca!")
                                            },
                                            Kind::Success,
                                        );
                                    }
                                    Err(e) => {
                                        let fallback = if e.message.is_empty() { "Não foi possível salvar a fila como playlist".to_owned() } else { e.message.clone() };
                                        toasts.show(edit_error_text(&e, &fallback), Kind::Error);
                                    }
                                }
                                saving.set(false);
                            });
                        },
                        input {
                            r#type: "text",
                            value: "{title}",
                            oninput: move |e| title.set(e.value()),
                            placeholder: "Nome da nova playlist",
                            "aria-label": "Nome da nova playlist",
                            maxlength: "150",
                            autofocus: true,
                        }
                        button { r#type: "submit", class: "queue-save-submit", disabled: title().trim().is_empty() || saving(),
                            if saving() { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } } else { "Salvar" }
                        }
                    }
                }
                div { class: "queue-now-playing-section",
                    span { class: "queue-section-label", "TOCANDO AGORA" }
                    div { class: "queue-item current", oncontextmenu: move |e| menu.open_at(&cur_t, &e, None),
                        div { class: "queue-item-thumb",
                            CoverImage { src: current.cover.clone(), alt: current.title.clone() }
                            if playing {
                                div { class: "queue-playing-waves", span {} span {} span {} }
                            }
                        }
                        div { class: "queue-item-info",
                            span { class: "queue-item-title", "{current.title}" }
                            ArtistLink { track: current.clone(), class: "queue-item-artist" }
                        }
                        span { class: "queue-item-time", "{format_duration(current.duration)}" }
                    }
                }
                div { class: "queue-upcoming-section",
                    div { class: "queue-upcoming-header",
                        span { class: "queue-section-label", "{up_label}" }
                        if !previous.is_empty() {
                            button {
                                r#type: "button",
                                class: "queue-prev-toggle",
                                "aria-expanded": "{show_previous()}",
                                onclick: move |_| show_previous.toggle(),
                                Icon { svg: icons::CHEVRON_RIGHT, size: 13, class: if show_previous() { "open" } else { "" } }
                                span { "Anteriores ({previous.len()})" }
                            }
                        }
                    }
                    div { class: "queue-list custom-scrollbar",
                        if show_previous() && !previous.is_empty() {
                            div { class: "queue-previous-group",
                                span { class: "queue-sub-label", "JÁ TOCADAS NESTA FILA" }
                                for (i, t) in previous.iter().cloned() {
                                    QueueRow { key: "{t.id}-{i}", track: t, idx: i, min_idx: 0, max_idx: index.saturating_sub(1), queue: queue.clone(), drag, over }
                                }
                                div { class: "queue-group-divider" }
                            }
                        }
                        if upcoming.is_empty() {
                            EmptyState {
                                icon: icons::DISC3,
                                title: "Nada a seguir",
                                text: if previous.is_empty() {
                                    "Toque uma playlist ou use o rádio automático para continuar."
                                } else {
                                    "Fim das próximas faixas. Ative o repetir ou o rádio automático."
                                },
                            }
                        } else {
                            for (i, t) in upcoming.iter().cloned() {
                                QueueRow { key: "{t.id}-{i}", track: t, idx: i, min_idx: index + 1, max_idx: n - 1, queue: queue.clone(), drag, over }
                            }
                        }
                    }
                }
            }
        }
    }
}
