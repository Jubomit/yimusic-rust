use std::cell::Cell;
use std::rc::Rc;

use dioxus::prelude::*;
use dioxus::web::WebEventExt;
use serde_json::json;
use wasm_bindgen::JsCast;
use yimusic_types::{is_video_id, Track};

use crate::bridge;
use crate::cache;
use crate::components::shared::{ArtistLink, CoverImage, EmptyState};
use crate::components::trackmenu::{edit_error_text, TrackMenuCtx};
use crate::dom::{self, ModalA11y};
use crate::icons::{self, Icon};
use crate::playlists::Playlists;
use crate::state::Player;
use crate::toast::{Kind, Toasts};
use crate::tracklist::format_duration;

const DIALOG_ID: &str = "queue-dialog";
const MAX_SAVED_QUEUE_TRACKS: usize = 200;

#[derive(Clone, PartialEq)]
struct QueueParts {
    index: usize,
    previous: Rc<Vec<usize>>,
    upcoming: Rc<Vec<usize>>,
}

fn partition(queue: &[Track], index: usize) -> QueueParts {
    let index = index.min(queue.len());
    let mut previous = Vec::with_capacity(index);
    let mut upcoming = Vec::with_capacity(queue.len().saturating_sub(index));
    for (i, _) in queue.iter().enumerate() {
        if i < index {
            previous.push(i);
        } else if i > index {
            upcoming.push(i);
        }
    }
    QueueParts {
        index,
        previous: Rc::new(previous),
        upcoming: Rc::new(upcoming),
    }
}

fn queue_item(e: &web_sys::MouseEvent) -> Option<web_sys::Element> {
    e.target()?
        .dyn_into::<web_sys::Element>()
        .ok()?
        .closest(".queue-item")
        .ok()?
}

fn toggle_item_class(e: &web_sys::MouseEvent, class: &str, on: bool) {
    if let Some(el) = queue_item(e) {
        let list = el.class_list();
        let _ = if on {
            list.add_1(class)
        } else {
            list.remove_1(class)
        };
    }
}

fn clear_drag_classes() {
    let Some(doc) = dom::document() else {
        return;
    };
    let Ok(nodes) = doc.query_selector_all(".queue-item") else {
        return;
    };
    for i in 0..nodes.length() {
        let Some(el) = nodes
            .item(i)
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
        else {
            continue;
        };
        let _ = el.class_list().remove_1("is-dragging");
        let _ = el.class_list().remove_1("is-drag-over");
    }
}

#[component]
fn QueueRow(
    idx: usize,
    min_idx: usize,
    max_idx: usize,
    queue: Rc<Vec<Track>>,
    drag: Rc<Cell<Option<usize>>>,
) -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let menu = use_context::<TrackMenuCtx>();
    let track = queue.get(idx).cloned().unwrap_or_default();
    let (t1, t3) = (track.clone(), track.clone());
    let q1 = queue.clone();
    let (d_start, d_end, d_drop) = (drag.clone(), drag.clone(), drag.clone());
    let label = format!("Reproduzir {} de {}", track.title, track.artist);
    rsx! {
        div {
            class: "queue-item",
            draggable: "true",
            "data-queue-index": "{idx}",
            ondragstart: move |e| {
                d_start.set(Some(idx));
                toggle_item_class(&e.as_web_event(), "is-dragging", true);
            },
            ondragover: move |e| {
                e.prevent_default();
                toggle_item_class(&e.as_web_event(), "is-drag-over", true);
            },
            ondragleave: move |e| toggle_item_class(&e.as_web_event(), "is-drag-over", false),
            ondrop: move |e| {
                e.prevent_default();
                let from = d_drop.replace(None);
                clear_drag_classes();
                if let Some(from) = from.filter(|f| *f != idx) {
                    player.move_queue_item(from, idx);
                }
            },
            ondragend: move |_| {
                d_end.set(None);
                clear_drag_classes();
            },
            oncontextmenu: move |e| menu.open_at(&t3, &e, None),
            button {
                r#type: "button",
                class: "queue-item-hit",
                "aria-label": "{label}",
                onclick: move |_| player.play_track(&t1, &q1),
            }
            span { class: "queue-grip", "aria-hidden": "true", title: "Arraste para reordenar", Icon { svg: icons::GRIP_VERTICAL, size: 14 } }
            div { class: "queue-item-thumb",
                CoverImage { src: track.cover.clone(), alt: track.title.clone() }
                div { class: "queue-play-hover", "aria-hidden": "true",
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

fn default_queue_title() -> String {
    let d = js_sys::Date::new_0();
    format!(
        "Fila • {:02}/{:02}/{}",
        d.get_date(),
        d.get_month() + 1,
        d.get_full_year()
    )
}

/// Formulário isolado: digitar o nome não re-renderiza o drawer nem a fila.
#[component]
fn SaveQueueForm(queue: Rc<Vec<Track>>, online: bool, on_close: EventHandler<()>) -> Element {
    let toasts = use_context::<Toasts>();
    let playlists = use_context::<Playlists>();
    let mut title = use_signal(default_queue_title);
    let mut saving = use_signal(|| false);
    rsx! {
        form {
            class: "queue-save-form",
            "data-no-media-keys": "true",
            onsubmit: move |e| {
                e.prevent_default();
                let t = title.peek().trim().to_owned();
                let take: Vec<String> = queue.iter().map(|t| t.id.clone()).take(MAX_SAVED_QUEUE_TRACKS).collect();
                if t.is_empty() || take.is_empty() || *saving.peek() {
                    return;
                }
                if !online {
                    if playlists.create(&t, queue.to_vec()).is_some() {
                        on_close.call(());
                    }
                    return;
                }
                saving.set(true);
                let total = queue.len();
                let on_close = on_close;
                spawn(async move {
                    match bridge::invoke::<_, String>("ytm_playlist_create", &json!({ "title": t, "videoIds": take })).await {
                        Ok(_) => {
                            cache::invalidate("library");
                            on_close.call(());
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
                "aria-busy": "{saving()}",
                "aria-label": if saving() { "Salvando playlist" } else { "Salvar" },
                if saving() { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } } else { "Salvar" }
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
    let mut save_open = use_signal(|| false);
    let drag = use_hook(|| Rc::new(Cell::new(None::<usize>)));
    let queue_src = use_memo(move || Rc::new(player.queue.read().clone()));
    let parts = use_memo(move || partition(&queue_src(), *player.index.read()));
    let queue = queue_src();
    let parts = parts();
    let online = *player.connected.read() && queue.iter().all(|t| is_video_id(&t.id));
    let index = parts.index;
    let previous = &parts.previous;
    let upcoming = &parts.upcoming;
    let n = queue.len();
    let current = player.current.read().clone();
    let playing = *player.playing.read();
    let count = format!("{n} {}", if n == 1 { "faixa" } else { "faixas" });
    let up_label = if upcoming.is_empty() {
        "A seguir".to_owned()
    } else {
        format!("A seguir ({})", upcoming.len())
    };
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
                            onclick: move |_| save_open.toggle(),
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
                    SaveQueueForm { queue: queue.clone(), online, on_close: move |_| save_open.set(false) }
                }
                div { class: "queue-now-playing-section",
                    span { class: "queue-section-label", "Tocando agora" }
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
                                span { class: "queue-sub-label", "Já tocadas nesta fila" }
                                for i in previous.iter().copied() {
                                    QueueRow { key: "{queue[i].id}-{i}", idx: i, min_idx: 0, max_idx: index.saturating_sub(1), queue: queue.clone(), drag: drag.clone() }
                                }
                                div { class: "queue-group-divider" }
                            }
                        }
                        if upcoming.is_empty() {
                            EmptyState {
                                icon: icons::DISC3,
                                title: "Nada a seguir",
                                text: if previous.is_empty() {
                                    "Toque uma playlist para continuar."
                                } else {
                                    "Fim da fila. Ative o repetir para continuar."
                                },
                            }
                        } else {
                            for i in upcoming.iter().copied() {
                                QueueRow { key: "{queue[i].id}-{i}", idx: i, min_idx: index + 1, max_idx: n - 1, queue: queue.clone(), drag: drag.clone() }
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

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            ..Track::empty()
        }
    }

    #[test]
    fn partition_keeps_indices_without_copying_tracks() {
        let queue = vec![track("a"), track("b"), track("c"), track("b")];
        let parts = partition(&queue, 2);
        assert_eq!(&*parts.previous, &[0, 1]);
        assert_eq!(&*parts.upcoming, &[3]);
        assert_eq!(parts.index, 2);
        assert_eq!(queue[parts.upcoming[0]].id, "b");
    }

    #[test]
    fn partition_clamps_stale_index() {
        let queue = vec![track("a"), track("b")];
        let parts = partition(&queue, 99);
        assert_eq!(parts.index, 2);
        assert_eq!(&*parts.previous, &[0, 1]);
        assert!(parts.upcoming.is_empty());
        let empty = partition(&[], 7);
        assert_eq!(empty.index, 0);
        assert!(empty.previous.is_empty() && empty.upcoming.is_empty());
    }
}
