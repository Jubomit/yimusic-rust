use dioxus::prelude::*;

use crate::components::shared::Avatar;
use crate::dom;
use crate::icons::{self, Icon};
use crate::state::{Nav, Player};

pub const MOODS: [(&str, &str, &str); 6] = [
    ("all", "Tudo", icons::SPARKLES),
    ("workout", "Treino pesado", icons::DUMBBELL),
    ("focus", "Foco e Estudo", icons::BRAIN),
    ("chill", "Relaxar", icons::COFFEE),
    ("commute", "Na Estrada", icons::CAR),
    ("party", "Festa & Energia", icons::ZAP),
];

#[derive(Clone, PartialEq, Default)]
pub struct HeaderAccount {
    pub connected: bool,
    pub name: String,
    pub avatar: String,
    pub premium: bool,
}

#[component]
pub fn Header() -> Element {
    let mut nav = use_context::<Nav>();
    let mood = nav.mood.read().clone();

    rsx! {
        header { class: "main-header",
            div { class: "mood-chips-container custom-scrollbar-x",
                for (id, label, svg) in MOODS {
                    button {
                        key: "{id}",
                        class: if mood == id { "mood-chip active" } else { "mood-chip" },
                        "aria-pressed": "{mood == id}",
                        onclick: move |_| nav.mood.set(id.to_owned()),
                        Icon { svg, size: 15 }
                        span { "{label}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn AccountButton(account: HeaderAccount) -> Element {
    let mut player = use_context::<Player>();
    let plan = if account.premium { " (Premium)" } else { "" };

    rsx! {
        div { class: "header-user-actions",
            if account.connected {
                div {
                    class: "user-profile-avatar-btn",
                    title: "{account.name}{plan}. Gerenciar conta",
                    "aria-label": "Gerenciar conta",
                    role: "button",
                    tabindex: "0",
                    onclick: move |_| player.show_account_modal.set(true),
                    onkeydown: move |e| {
                        if dom::press_key(&e) {
                            player.show_account_modal.set(true);
                        }
                    },
                    Avatar { src: account.avatar.clone(), alt: account.name.clone() }
                    span { class: "user-online-pip" }
                }
            } else {
                button {
                    class: "btn btn--secondary header-login-btn",
                    title: "Vincular Conta do YouTube / Google",
                    onclick: move |_| player.show_account_modal.set(true),
                    Icon { svg: icons::LOG_IN, size: 15 }
                    span { "Fazer Login" }
                }
            }
        }
    }
}
