use dioxus::prelude::*;

use crate::dom::ModalA11y;
use crate::icons::{self, Icon};
use crate::state::Nav;

const GROUPS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Reprodução",
        &[
            ("Espaço", "Tocar / pausar"),
            ("← / →", "Faixa anterior / próxima"),
            ("M", "Silenciar / restaurar o volume"),
        ],
    ),
    (
        "Volume",
        &[
            ("Ctrl + ↑ / Ctrl + ↓", "Aumenta / diminui 5%"),
            ("Shift + setas (no slider)", "Ajuste fino de 5%"),
        ],
    ),
    (
        "Posição na faixa (slider)",
        &[
            ("← / →", "Volta / avança 5 segundos"),
            ("Shift + ← / →", "Volta / avança 15 segundos"),
            ("Home / End", "Início / quase o fim da faixa"),
        ],
    ),
    (
        "Janela",
        &[
            ("Ctrl + B", "Recolhe / expande o menu"),
            ("?", "Abre esta lista de atalhos"),
            ("Esc", "Fecha"),
        ],
    ),
];

const DIALOG_ID: &str = "shortcuts-dialog";

#[component]
pub fn ShortcutsModal() -> Element {
    let mut nav = use_context::<Nav>();
    let mut a11y = use_signal(|| None::<ModalA11y>);

    rsx! {
        div {
            class: "modal-backdrop eq-modal-backdrop",
            onclick: move |_| nav.show_shortcuts.set(false),
            div {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Atalhos de teclado",
                class: "modal-card eq-modal-card shortcuts-modal custom-scrollbar",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || nav.show_shortcuts.set(false)))),
                div { class: "eq-header",
                    div { class: "eq-title-wrap",
                        Icon { svg: icons::KEYBOARD, size: 20 }
                        div {
                            h3 { "Atalhos de teclado" }
                            p { "Valem fora dos campos de texto; os sliders usam as próprias setas" }
                        }
                    }
                    button {
                        class: "icon-btn icon-btn--close",
                        title: "Fechar",
                        "aria-label": "Fechar lista de atalhos",
                        onclick: move |_| nav.show_shortcuts.set(false),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "shortcuts-body",
                    for (title, items) in GROUPS {
                        section { key: "{title}", class: "shortcuts-group",
                            h4 { "{title}" }
                            ul {
                                for (keys, desc) in items.iter() {
                                    li { key: "{keys}", kbd { "{keys}" } span { "{desc}" } }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
