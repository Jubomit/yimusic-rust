use dioxus::prelude::*;

use crate::bridge;
use crate::icons::{self, Icon};
use crate::state::{Nav, Player, Tab};

fn window_cmd(cmd: &'static str) {
    spawn(async move {
        let _ = bridge::invoke0::<()>(cmd).await;
    });
}

#[component]
pub fn TitleBar(#[props(default)] is_login: bool, maximized: ReadSignal<bool>) -> Element {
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
                        svg { xmlns: "http://www.w3.org/2000/svg", view_box: "0 0 64 64", width: "26", height: "26", "aria-hidden": "true", dangerous_inner_html: r##"<defs><linearGradient id="yi_tb_bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#ff3b5c"/><stop offset="55%" stop-color="#e60032"/><stop offset="100%" stop-color="#9e0022"/></linearGradient><radialGradient id="yi_tb_glow" cx="28%" cy="18%" r="70%"><stop offset="0%" stop-color="#ff8fa3" stop-opacity="0.38"/><stop offset="100%" stop-color="#ff0033" stop-opacity="0"/></radialGradient><mask id="yi_tb_cut"><rect width="64" height="64" fill="#fff"/><path d="M18.5 14.5L32.8 31.8V49" fill="none" stroke="#000" stroke-width="4.8" stroke-linecap="round" stroke-linejoin="round"/><path d="M41.5 21.5L32.8 31.8" fill="none" stroke="#000" stroke-width="4.8" stroke-linecap="round"/></mask></defs><rect width="64" height="64" rx="14" fill="url(#yi_tb_bg)"/><rect width="64" height="64" rx="14" fill="url(#yi_tb_glow)"/><path d="M20.5 16c0-2.3 2.5-3.7 4.4-2.5l24.5 15.8c1.8 1.2 1.8 3.8 0 5L24.9 50.1c-1.9 1.2-4.4-.2-4.4-2.5V16z" fill="#fff" mask="url(#yi_tb_cut)"/>"## }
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
                            placeholder: "Pesquisar músicas, artistas, álbuns e podcasts no YiMusic...",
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
                div { class: "window-controls-divider" }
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
