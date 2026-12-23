use std::rc::Rc;

use dioxus::prelude::*;

use crate::components::shared::{open_external, EmptyState, TracksHeader, VirtualTrackList};
use crate::icons::{self, Icon};
use crate::state::Player;
use crate::toast::{Kind, Toasts};
use crate::youtube::video_id;

const SITE: &str = "https://music.youtube.com/";

#[component]
pub fn YouTubeView() -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let mut link = use_signal(String::new);
    let list = Rc::new(player.links.list.read().clone());

    let submit = move |e: FormEvent| {
        e.prevent_default();
        let Some(id) = video_id(&link.peek()) else {
            toasts.show(
                "Cole o link de um vídeo ou de uma música do YouTube.",
                Kind::Error,
            );
            return;
        };
        let track = player.links.add(&id);
        link.set(String::new());
        player.play_track(&track, &[]);
    };

    rsx! {
        div { class: "youtube-view",
            div { class: "section-header",
                div {
                    h1 { class: "section-title", "YouTube" }
                    p { class: "youtube-lead", "Cole um link para tocar no player oficial, dentro do app. Anúncios aparecem normalmente para quem não tem Premium." }
                }
            }
            form { class: "youtube-form", onsubmit: submit, "data-no-media-keys": "true",
                input {
                    r#type: "text",
                    id: "youtube-link",
                    value: "{link}",
                    placeholder: "https://music.youtube.com/watch?v=…",
                    "aria-label": "Link do YouTube",
                    maxlength: "300",
                    oninput: move |e| link.set(e.value()),
                }
                button { r#type: "submit", class: "btn btn--primary", disabled: link().trim().is_empty(),
                    Icon { svg: icons::PLAY, size: 16, fill: "currentColor" }
                    span { "Tocar" }
                }
                button { r#type: "button", class: "btn btn--secondary", onclick: move |_| open_external(SITE.into()),
                    Icon { svg: icons::EXTERNAL_LINK, size: 16 }
                    span { "Procurar no YouTube Music" }
                }
            }
            div { class: "tracks-table-container",
                if list.is_empty() {
                    EmptyState {
                        icon: icons::LINK2,
                        title: "Nenhum link ainda",
                        text: "Os links que você tocar ficam guardados aqui, só neste computador.",
                    }
                } else {
                    div { class: "top-tracks-table",
                        TracksHeader {}
                        VirtualTrackList { tracks: list.clone(), queue: list.clone() }
                    }
                }
            }
        }
    }
}
