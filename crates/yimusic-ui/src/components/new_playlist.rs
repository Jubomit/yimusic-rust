use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::PlaylistCard;

use crate::bridge;
use crate::cache;
use crate::components::shared::YtMusicMark;
use crate::components::trackmenu::edit_error_text;
use crate::dom::ModalA11y;
use crate::icons::{self, Icon};
use crate::playlists::{clean_name, Playlists};
use crate::state::{Nav, NewPlaylistIn, Player, Tab};
use crate::toast::{Kind, Toasts};

const DIALOG_ID: &str = "new-playlist-dialog";

#[component]
pub fn NewPlaylistModal() -> Element {
    let mut nav = use_context::<Nav>();
    let toasts = use_context::<Toasts>();
    let playlists = use_context::<Playlists>();
    let connected = *use_context::<Player>().connected.read();
    let mut name = use_signal(String::new);
    let mut online = use_signal(|| *nav.new_playlist.peek() != Some(NewPlaylistIn::Computer));
    let mut busy = use_signal(|| false);
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let to_account = connected && online();
    let mut close = move || {
        if !*busy.peek() {
            nav.new_playlist.set(None);
        }
    };

    let submit = move |e: FormEvent| {
        e.prevent_default();
        let Some(title) = clean_name(&name.peek()) else {
            return;
        };
        if *busy.peek() {
            return;
        }
        if !to_account {
            if let Some(id) = playlists.create(&title, Vec::new()) {
                nav.new_playlist.set(None);
                nav.local_playlist.set(id);
                nav.tab.set(Tab::LocalPlaylist);
            }
            return;
        }
        busy.set(true);
        spawn_forever(async move {
            let args = json!({ "title": title, "videoIds": [] });
            let result = bridge::invoke::<_, String>("ytm_playlist_create", &args).await;
            busy.set(false);
            match result {
                Ok(id) => {
                    cache::invalidate("library");
                    toasts.show(
                        format!("Playlist \"{title}\" criada no YouTube Music"),
                        Kind::Success,
                    );
                    nav.new_playlist.set(None);
                    nav.open_playlist(PlaylistCard {
                        id,
                        kind: "playlist".into(),
                        title,
                        ..PlaylistCard::default()
                    });
                }
                Err(e) => toasts.show(
                    edit_error_text(&e, "Não foi possível criar a playlist"),
                    Kind::Error,
                ),
            }
        });
    };

    rsx! {
        div { class: "modal-backdrop atp-backdrop", onclick: move |_| close(),
            div {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Nova playlist",
                "data-no-media-keys": "true",
                class: "modal-card atp-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, close))),
                div { class: "atp-header",
                    div { class: "atp-header-title", h3 { "Nova playlist" } }
                    button { r#type: "button", class: "icon-btn icon-btn--close", title: "Fechar", "aria-label": "Fechar", disabled: busy(), onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                form { class: "new-playlist-form", onsubmit: submit,
                    input {
                        r#type: "text",
                        id: "new-playlist-name",
                        "data-autofocus": "true",
                        "aria-label": "Nome da nova playlist",
                        placeholder: "Nome da playlist",
                        maxlength: "80",
                        value: "{name}",
                        oninput: move |e| name.set(e.value()),
                    }
                    if connected {
                        div { class: "new-playlist-where", role: "radiogroup", "aria-label": "Onde criar",
                            for (account, label, hint) in [
                                (true, "YouTube Music", "Privada, na sua conta"),
                                (false, "Neste computador", "Só no YiMusic"),
                            ] {
                                label { key: "{label}", class: if online() == account { "new-playlist-option active" } else { "new-playlist-option" },
                                    input {
                                        r#type: "radio",
                                        name: "new-playlist-where",
                                        checked: online() == account,
                                        disabled: busy(),
                                        onchange: move |_| online.set(account),
                                    }
                                    if account {
                                        YtMusicMark { size: 22 }
                                    } else {
                                        Icon { svg: icons::MONITOR, size: 22 }
                                    }
                                    span { class: "atp-item-text",
                                        span { class: "atp-item-title", "{label}" }
                                        span { class: "atp-track-artist", "{hint}" }
                                    }
                                }
                            }
                        }
                    }
                    button { r#type: "submit", class: "btn btn--primary btn--lg", disabled: name().trim().is_empty() || busy(),
                        if busy() {
                            Icon { svg: icons::LOADER2, size: 16, class: "animate-spin" }
                        }
                        span { if busy() { "Criando…" } else { "Criar" } }
                    }
                }
            }
        }
    }
}
