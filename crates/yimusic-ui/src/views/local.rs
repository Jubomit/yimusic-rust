use std::rc::Rc;

use dioxus::prelude::*;
use yimusic_types::Track;

use crate::components::shared::{
    play_all, use_menu_close, AsyncState, EmptyState, MosaicCover, RowCtx, TrackToolbar,
    VirtualTrackList,
};
use crate::icons::{self, Icon};
use crate::local::Local;
use crate::playlists::Playlists;
use crate::state::{Nav, Player, Tab};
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

fn totals(tracks: &[Track]) -> String {
    let n = tracks.len();
    let secs: f64 = tracks.iter().map(|t| t.duration).sum();
    let noun = if n == 1 { "música" } else { "músicas" };
    format!("{n} {noun}, {}", length(secs))
}

#[component]
fn Cover(tracks: Rc<Vec<Track>>, alt: String) -> Element {
    let covers = tracks
        .iter()
        .map(|t| t.cover.as_str())
        .filter(|c| !c.is_empty())
        .collect::<std::collections::HashSet<_>>()
        .len();
    rsx! {
        div { class: "detail-cover-box local-box",
            if covers > 1 {
                MosaicCover { tracks, alt }
            } else if let Some(t) = tracks.iter().find(|t| !t.cover.is_empty()) {
                img { src: "{t.cover}", alt: "{alt}" }
            } else {
                Icon { svg: icons::MUSIC, size: 80 }
            }
        }
    }
}

#[component]
fn PlayButtons(visible: Rc<Vec<Track>>) -> Element {
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let (v1, v2) = (visible.clone(), visible);
    rsx! {
        button { r#type: "button", class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
            Icon { svg: icons::PLAY, size: 19, fill: "currentColor", stroke_width: 0.0 }
            span { "Tocar" }
        }
        button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
            Icon { svg: icons::SHUFFLE, size: 19 }
            span { "Aleatório" }
        }
    }
}

#[component]
fn MoreMenu(label: String, children: Element) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "more-menu",
            button {
                r#type: "button",
                class: "icon-btn hero-icon-btn",
                "aria-label": "{label}",
                "aria-haspopup": "menu",
                "aria-expanded": "{open}",
                title: "{label}",
                onclick: move |_| open.toggle(),
                Icon { svg: icons::ELLIPSIS, size: 22 }
            }
            if open() {
                MoreList { on_close: move |_| open.set(false), {children} }
            }
        }
    }
}

#[component]
fn MoreList(on_close: EventHandler<()>, children: Element) -> Element {
    use_menu_close(".more-menu", move || on_close.call(()));
    rsx! {
        div { class: "track-menu more-list", role: "menu", onclick: move |_| on_close.call(()), {children} }
    }
}

#[component]
pub fn LocalView() -> Element {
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
    let total = tracks.len();
    let query = nav.search.read().clone();

    rsx! {
        div { class: "local-view",
            div { class: "playlist-detail-hero",
                Cover { tracks: tracks.clone(), alt: "Capas da sua biblioteca" }
                div { class: "detail-meta",
                    h1 { class: "detail-title", "Biblioteca" }
                    p { class: "detail-desc",
                        if total > 0 { "Suas músicas neste computador. {totals(&tracks)}" } else { "Suas músicas neste computador. Tocam sem internet e sem conta." }
                    }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            PlayButtons { visible: visible.clone() }
                        }
                        button {
                            r#type: "button",
                            id: "btn-add-folder",
                            class: if total == 0 { "btn btn--primary btn--lg hero-play-btn" } else { "btn btn--secondary btn--lg hero-shuffle-btn" },
                            disabled: busy,
                            onclick: move |_| local.add(true),
                            Icon { svg: icons::PLUS, size: 19 }
                            span { "Adicionar pasta" }
                        }
                        MoreMenu { label: "Mais opções da biblioteca",
                            button { r#type: "button", role: "menuitem", id: "btn-add-files", disabled: busy, onclick: move |_| local.add(false),
                                Icon { svg: icons::FILE_TEXT, size: 18 }
                                span { "Adicionar arquivos" }
                            }
                            button { r#type: "button", role: "menuitem", id: "btn-refresh-local", disabled: busy || total == 0, onclick: move |_| local.refresh(),
                                Icon { svg: icons::REFRESH_CW, size: 18 }
                                span { "Atualizar pastas" }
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
                    placeholder: "Buscar na biblioteca",
                }
                if visible.is_empty() {
                    EmptyState {
                        icon: icons::SEARCH_X,
                        title: "Nenhuma música encontrada",
                        text: "Nada em “{query.trim()}”. Tente outro título, artista ou álbum.",
                    }
                } else {
                    div { class: "top-tracks-table",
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

#[component]
pub fn PlaylistView() -> Element {
    let mut nav = use_context::<Nav>();
    let playlists = use_context::<Playlists>();
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());
    let mut renaming = use_signal(|| false);
    let mut name = use_signal(String::new);
    let id = nav.local_playlist.read().clone();
    let mut shown_id = use_signal(|| id.clone());
    if *shown_id.peek() != id {
        shown_id.set(id.clone());
        query.set(String::new());
        renaming.set(false);
    }
    let Some(playlist) = playlists.get(&id) else {
        return rsx! {
            EmptyState { icon: icons::LIST_MUSIC, title: "Esta playlist não existe mais" }
        };
    };
    let tracks = Rc::new(playlist.tracks.clone());
    let total = tracks.len();
    let visible = Rc::new(tracklist::sort_tracks(
        tracklist::filter_tracks(&tracks, &query()),
        &sort(),
    ));
    let text = query();
    let (rename_id, remove_id, old_name) = (id.clone(), id.clone(), playlist.name.clone());

    rsx! {
        div { class: "local-view playlist-view",
            div { class: "playlist-detail-hero",
                Cover { tracks: tracks.clone(), alt: "Capas de {playlist.name}" }
                div { class: "detail-meta",
                    if renaming() {
                        form {
                            class: "rename-form",
                            "data-no-media-keys": "true",
                            onsubmit: move |e| {
                                e.prevent_default();
                                playlists.rename(&rename_id, &name.peek());
                                renaming.set(false);
                            },
                            input {
                                r#type: "text",
                                "aria-label": "Nome da playlist",
                                maxlength: "80",
                                value: "{name}",
                                autofocus: true,
                                oninput: move |e| name.set(e.value()),
                                onkeydown: move |e| if e.key() == Key::Escape { renaming.set(false) },
                            }
                            button { r#type: "submit", class: "btn btn--primary btn--lg", disabled: name().trim().is_empty(), "Salvar" }
                        }
                    } else {
                        h1 { class: "detail-title", title: "{playlist.name}", "{playlist.name}" }
                    }
                    p { class: "detail-desc", if total == 0 { "Nenhuma música ainda" } else { "{totals(&tracks)}" } }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            PlayButtons { visible: visible.clone() }
                        }
                        MoreMenu { label: "Editar ou excluir",
                            button { r#type: "button", role: "menuitem", onclick: move |_| {
                                    name.set(old_name.clone());
                                    renaming.set(true);
                                },
                                Icon { svg: icons::PENCIL, size: 18 }
                                span { "Mudar o nome" }
                            }
                            button { r#type: "button", role: "menuitem", id: "btn-delete-playlist", onclick: move |_| {
                                    playlists.remove(&remove_id);
                                    nav.tab.set(Tab::Home);
                                },
                                Icon { svg: icons::TRASH2, size: 18 }
                                span { "Excluir playlist" }
                            }
                        }
                    }
                }
            }
            if total == 0 {
                EmptyState {
                    icon: icons::PLUS,
                    title: "Comece a montar",
                    text: "Na biblioteca, abra o menu de uma música e escolha “Adicionar à playlist”.",
                    action: Some(("Abrir a biblioteca".to_owned(), EventHandler::new(move |_| nav.tab.set(Tab::Local)))),
                }
            } else {
                TrackToolbar {
                    key: "{id}",
                    query: text.clone(),
                    on_query: move |v| query.set(v),
                    sort: sort(),
                    on_sort: move |v| sort.set(v),
                    shown: visible.len(),
                    total,
                    placeholder: "Buscar na playlist",
                    natural: "Ordem da playlist",
                }
                if visible.is_empty() {
                    EmptyState { icon: icons::SEARCH_X, title: "Nenhuma música encontrada", text: "Nada em “{text.trim()}”." }
                } else {
                    div { class: "top-tracks-table",
                        VirtualTrackList { tracks: visible.clone(), queue: visible.clone(), row_ctx: Some(RowCtx { playlist_id: id.clone() }) }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_length_is_readable() {
        assert_eq!(length(200.0), "3 min");
        assert_eq!(length(3600.0), "1 h");
        assert_eq!(length(5000.0), "1 h 23 min");
        let t = Track {
            duration: 188.0,
            ..Track::default()
        };
        assert_eq!(totals(&[t]), "1 música, 3 min");
    }
}
