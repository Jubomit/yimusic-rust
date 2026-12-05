use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use crate::bridge;
use crate::desktop::Desktop;
use crate::dom::ModalA11y;
use crate::downloads::Downloads;
use crate::icons::{self, Icon};
use crate::state::Player;

const DIALOG_ID: &str = "close-confirm-dialog";

fn dismiss(mut desktop: Desktop) {
    desktop.show_close_prompt.set(false);
}

fn choose(mut desktop: Desktop, to_tray: bool, remember: bool) {
    desktop.show_close_prompt.set(false);
    spawn_forever(async move {
        if to_tray {
            if bridge::invoke0::<()>("window_hide_to_tray").await.is_err() {
                desktop.show_close_prompt.set(true);
                return;
            }
            if remember {
                desktop.remember_close(true).await;
            }
            return;
        }
        if remember {
            desktop.remember_close(false).await;
        }
        let _ = bridge::invoke0::<()>("window_quit").await;
    });
}

#[component]
pub fn CloseConfirm() -> Element {
    let desktop = use_context::<Desktop>();
    let player = use_context::<Player>();
    let downloads = use_context::<Downloads>();
    let mut remember = use_signal(|| false);
    let mut a11y = use_signal(|| None::<ModalA11y>);

    let mini = *player.mini.read();
    let queued = !downloads.progress.read().is_empty();
    let tray_label = if mini {
        "Manter tocando"
    } else {
        "Manter na bandeja"
    };
    let quit_label = if mini { "Fechar" } else { "Fechar o YiMusic" };
    let quit_desc = if queued {
        "A reprodução e os downloads param."
    } else {
        "A reprodução para na hora."
    };

    rsx! {
        div {
            class: "modal-backdrop close-confirm-backdrop",
            onclick: move |_| dismiss(desktop),
            div {
                id: DIALOG_ID,
                class: if mini { "modal-card close-confirm-card is-compact" } else { "modal-card close-confirm-card" },
                role: "alertdialog",
                "aria-modal": "true",
                "aria-labelledby": "close-confirm-title",
                "aria-describedby": "close-confirm-desc",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || dismiss(desktop)))),
                div { class: "close-confirm-head",
                    h2 { id: "close-confirm-title", "Fechar o YiMusic?" }
                    p { id: "close-confirm-desc",
                        "Escolha o que acontece com a reprodução."
                    }
                }
                div { class: "close-confirm-options",
                    button {
                        r#type: "button",
                        class: "cc-option cc-option-tray",
                        "data-autofocus": "true",
                        onclick: move |_| choose(desktop, true, remember()),
                        span { class: "cc-option-icon", "aria-hidden": "true",
                            Icon { svg: icons::MONITOR, size: 16 }
                        }
                        span { class: "cc-option-copy",
                            strong { "{tray_label}" }
                            if !mini {
                                span { "A música continua tocando na bandeja." }
                            }
                        }
                    }
                    button {
                        r#type: "button",
                        class: "cc-option cc-option-quit",
                        onclick: move |_| choose(desktop, false, remember()),
                        span { class: "cc-option-icon", "aria-hidden": "true",
                            Icon { svg: icons::LOG_OUT, size: 16 }
                        }
                        span { class: "cc-option-copy",
                            strong { "{quit_label}" }
                            if !mini {
                                span { "{quit_desc}" }
                            }
                        }
                    }
                }
                div { class: "close-confirm-foot",
                    label { class: "close-confirm-remember",
                        input {
                            r#type: "checkbox",
                            checked: remember(),
                            "aria-label": "Não perguntar novamente",
                            onchange: move |e| remember.set(e.checked()),
                        }
                        span { "Não perguntar novamente" }
                    }
                    button {
                        r#type: "button",
                        class: "btn btn--ghost cc-cancel",
                        onclick: move |_| dismiss(desktop),
                        "Cancelar"
                    }
                }
            }
        }
    }
}
