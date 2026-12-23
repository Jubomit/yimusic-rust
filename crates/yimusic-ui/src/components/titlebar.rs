use dioxus::prelude::*;

use crate::bridge;
use crate::components::header::{AccountButton, HeaderAccount};
use crate::icons::{self, Icon};
use crate::state::{Nav, Player, Tab};

fn window_cmd(cmd: &'static str) {
    spawn(async move {
        let _ = bridge::invoke0::<()>(cmd).await;
    });
}

#[component]
pub fn TitleBar(
    #[props(default)] is_login: bool,
    maximized: ReadSignal<bool>,
    #[props(default)] account: Option<HeaderAccount>,
) -> Element {
    let mut nav = use_context::<Nav>();
    let mut player = use_context::<Player>();
    let search = nav.search.read().clone();
    let mini = *player.mini.read();

    rsx! {
        header {
            class: if is_login { "titlebar select-none titlebar-login-mode" } else { "titlebar select-none" },
            "data-tauri-drag-region": "true",
            div { class: "titlebar-left", "data-tauri-drag-region": "true",
                div {
                    class: "titlebar-logo",
                    "aria-label": "Início",
                    role: "button",
                    tabindex: "0",
                    onclick: move |_| if !is_login { nav.tab.set(Tab::Home) },
                    onkeydown: move |e| {
                        if matches!(e.key(), Key::Enter) || e.code() == Code::Space {
                            e.prevent_default();
                            e.stop_propagation();
                            if !is_login { nav.tab.set(Tab::Home) }
                        }
                    },
                    div { class: "logo-badge",
                        Icon { svg: icons::PLAY, size: 24, fill: "currentColor", stroke_width: 0.0 }
                    }
                    span { class: "logo-text", "YiMusic" }
                }
            }
            div { class: "titlebar-center", "data-tauri-drag-region": "true",
                if !is_login {
                    div { class: "desktop-search-box",
                        Icon { svg: icons::SEARCH, size: 16, class: "search-icon" }
                        input {
                            r#type: "text",
                            "aria-label": "Pesquisar",
                            placeholder: "Buscar música, artista ou álbum",
                            value: "{search}",
                            oninput: move |e| {
                                let v = e.value();
                                if *nav.tab.peek() != Tab::Search && !v.trim().is_empty() {
                                    nav.tab.set(Tab::Search);
                                }
                                nav.search.set(v);
                            },
                            // C-09: Esc limpa a busca (o foco fica no campo).
                            onkeydown: move |e| {
                                if e.key() == Key::Escape && !nav.search.peek().is_empty() {
                                    e.prevent_default();
                                    nav.search.set(String::new());
                                }
                            },
                        }
                        if !search.is_empty() {
                            button { class: "search-clear-btn", r#type: "button", "aria-label": "Limpar busca", onclick: move |_| nav.search.set(String::new()),
                                Icon { svg: icons::X, size: 14 }
                            }
                        }
                    }
                }
            }
            div { class: "titlebar-right", "data-tauri-drag-region": "true",
                if !is_login {
                    button {
                        class: if mini { "titlebar-tool-btn active" } else { "titlebar-tool-btn" },
                        title: "Alternar Modo Mini-Player Flutuante",
                        "aria-label": "Alternar mini-player",
                        "aria-pressed": "{mini}",
                        onclick: move |_| crate::components::miniplayer::set_mini(player, !mini),
                        Icon { svg: icons::PICTURE_IN_PICTURE2, size: 16 }
                    }
                    button {
                        class: "titlebar-tool-btn",
                        title: "Abrir Equalizador de Áudio",
                        "aria-label": "Abrir equalizador de áudio",
                        onclick: move |_| player.show_equalizer.set(true),
                        Icon { svg: icons::SLIDERS_HORIZONTAL, size: 16 }
                    }
                }
                if !is_login {
                    AccountButton { account: account.unwrap_or_default() }
                }
                div { class: "window-controls",
                    button { class: "win-btn win-minimize", title: "Minimizar", "aria-label": "Minimizar", onclick: move |_| window_cmd("window_minimize"),
                        Icon { svg: icons::MINUS, size: 14 }
                    }
                    button {
                        class: "win-btn win-maximize",
                        title: if maximized() { "Restaurar" } else { "Maximizar" },
                        "aria-label": if maximized() { "Restaurar" } else { "Maximizar" },
                        onclick: move |_| window_cmd("window_maximize"),
                        Icon { svg: icons::SQUARE, size: 12 }
                    }
                    button { class: "win-btn win-close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| window_cmd("window_close"),
                        Icon { svg: icons::X, size: 15 }
                    }
                }
            }
        }
    }
}
