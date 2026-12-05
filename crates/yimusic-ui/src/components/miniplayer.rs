use dioxus::prelude::*;

use crate::bridge;
use crate::components::shared::{ArtistLink, CoverImage};
use crate::components::trackmenu::TrackMenuCtx;
use crate::icons::{self, Icon};
use crate::lyrics::active_index;
use crate::state::{format_time, Player};
use crate::timeline::use_timeline_drag;
use crate::userdata::UserData;

pub fn set_mini(mut player: Player, on: bool) {
    let on = on && *player.account_ok.peek() && !player.current.peek().id.is_empty();
    player.mini.set(on);
    dioxus::core::spawn_forever(async move {
        // Alinha a UI ao estado real da janela: se o backend recusar (PIN,
        // limite de taxa, erro de janela), não fica layout mini em janela normal.
        match bridge::invoke::<_, bool>("window_set_mini", &serde_json::json!({ "enable": on }))
            .await
        {
            Ok(active) if active != on => player.mini.set(active),
            Err(_) if on => player.mini.set(false),
            _ => {}
        }
    });
}

#[component]
pub fn MiniPlayer() -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let menu = use_context::<TrackMenuCtx>();
    let track = player.current.read().clone();
    let playing = *player.playing.read();
    let muted = *player.muted.read();
    let liked = data.is_liked(&track.id);
    let accent = if track.color.is_empty() {
        "#ff0033".to_owned()
    } else {
        track.color.clone()
    };
    let has = !track.id.is_empty();
    let heart_fill = if liked { "currentColor" } else { "none" };
    let (t1, t2) = (track.clone(), track.clone());

    rsx! {
        div { class: "mini-player-overlay is-native-window",
            div { class: "mini-player-card glass-panel", style: "--accent: {accent};",
                div { class: "mini-ambient-glow", style: "background: {accent};" }
                div { class: "mini-topbar", "data-tauri-drag-region": "true", ondoubleclick: move |_| set_mini(player, false),
                    div { class: "mini-logo", "data-tauri-drag-region": "true",
                        span { class: "mini-dot" }
                        span { "data-tauri-drag-region": "true", "YiMusic Mini" }
                        MiniTimeReadout {}
                    }
                    div { class: "mini-top-actions", ondoubleclick: move |e| e.stop_propagation(),
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: if muted { "Ativar som" } else { "Silenciar" },
                            "aria-label": if muted { "Ativar som" } else { "Silenciar" },
                            onclick: move |_| player.toggle_mute(),
                            Icon { svg: if muted { icons::VOLUME_X } else { icons::VOLUME2 }, size: 13 }
                        }
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: "Minimizar janela",
                            "aria-label": "Minimizar janela",
                            onclick: move |_| {
                                spawn(async move {
                                    let _ = bridge::invoke0::<()>("window_minimize").await;
                                });
                            },
                            Icon { svg: icons::MINUS, size: 13 }
                        }
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: "Expandir para o App Completo",
                            "aria-label": "Expandir para o App Completo",
                            onclick: move |_| set_mini(player, false),
                            Icon { svg: icons::MAXIMIZE2, size: 13 }
                        }
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: "Sair do Mini-Player",
                            "aria-label": "Sair do Mini-Player",
                            onclick: move |_| set_mini(player, false),
                            Icon { svg: icons::X, size: 14 }
                        }
                    }
                }
                div { class: "mini-body",
                    div { class: "mini-thumb-wrap", ondoubleclick: move |_| set_mini(player, false),
                        CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: "mini-thumb" }
                    }
                    div { class: "mini-details",
                        h4 { class: "mini-title", title: "{track.title}", "{track.title}" }
                        MiniLyric { track: track.clone() }
                        div { class: "mini-controls-row",
                            button {
                                r#type: "button",
                                class: if liked { "mini-like-btn liked" } else { "mini-like-btn" },
                                title: if liked { "Remover das curtidas" } else { "Curtir" },
                                "aria-label": if liked { "Remover das curtidas" } else { "Curtir" },
                                disabled: !has,
                                onclick: move |_| data.toggle_like(&t1),
                                Icon { svg: icons::HEART, size: 15, fill: heart_fill }
                            }
                            button {
                                r#type: "button",
                                class: "mini-like-btn",
                                title: "Adicionar à playlist",
                                "aria-label": "Adicionar à playlist",
                                disabled: !has,
                                onclick: move |_| {
                                    set_mini(player, false);
                                    menu.open_add_to_playlist(&t2);
                                },
                                Icon { svg: icons::LIST_PLUS, size: 15 }
                            }
                            button { r#type: "button", class: "mini-ctrl-btn", title: "Anterior", "aria-label": "Faixa anterior", onclick: move |_| player.prev_track(),
                                Icon { svg: icons::SKIP_BACK, size: 15 }
                            }
                            button {
                                r#type: "button",
                                class: if playing { "mini-play-btn is-playing" } else { "mini-play-btn" },
                                title: if playing { "Pausar" } else { "Reproduzir" },
                                "aria-label": if playing { "Pausar" } else { "Reproduzir" },
                                onclick: move |_| player.toggle_play(),
                                Icon { svg: icons::PLAY, size: 15, fill: "currentColor", class: "pp-icon play-icon" }
                                Icon { svg: icons::PAUSE, size: 15, fill: "currentColor", class: "pp-icon pause-icon" }
                            }
                            button { r#type: "button", class: "mini-ctrl-btn", title: "Próxima", "aria-label": "Próxima faixa", onclick: move |_| player.next_track(false),
                                Icon { svg: icons::SKIP_FORWARD, size: 15 }
                            }
                            button {
                                r#type: "button",
                                class: "mini-lyrics-btn",
                                title: "Letras Sincronizadas",
                                "aria-label": "Letras Sincronizadas",
                                onclick: move |_| {
                                    set_mini(player, false);
                                    player.show_lyrics.set(true);
                                },
                                Icon { svg: icons::MIC2, size: 14 }
                            }
                        }
                    }
                }
                MiniProgress {}
            }
        }
    }
}

#[component]
fn MiniTimeReadout() -> Element {
    let player = use_context::<Player>();
    let duration = *player.duration.read();
    if duration <= 0.0 {
        return rsx! {};
    }
    let current = *player.current_time.read();
    rsx! {
        span { class: "mini-time-readout", "{format_time(current)} / {format_time(duration)}" }
    }
}

#[component]
fn MiniProgress() -> Element {
    let mut player = use_context::<Player>();
    let duration = *player.duration.read();
    let current = *player.current_time.read();
    let drag = use_timeline_drag(false);
    let shown = drag.shown(current);
    let progress = if duration > 0.0 {
        (shown / duration * 100.0).min(100.0)
    } else {
        0.0
    };
    rsx! {
        div {
            class: "mini-progress-bar",
            role: "slider",
            tabindex: "0",
            "aria-label": "Posição na faixa",
            "aria-valuemin": "0",
            "aria-valuemax": "{duration.round()}",
            "aria-valuenow": "{current.round()}",
            "aria-valuetext": "{format_time(current)} de {format_time(duration)}",
            onpointerdown: move |e| drag.down(&e, duration),
            onpointermove: move |e| drag.moved(&e, duration),
            onpointerup: move |e| drag.up(&e, duration, |t| player.seek_to(t)),
            onpointercancel: move |_| drag.cancel(),
            onpointerleave: move |_| drag.leave(),
            div { class: "mini-progress-fill", style: "width: {progress}%;" }
        }
    }
}

#[component]
fn MiniLyric(track: yimusic_types::Track) -> Element {
    let player = use_context::<Player>();
    let lyr = player.lyrics.read().clone();
    let line = if lyr.id == track.id {
        let time = *player.current_time.read() + player.lyric_offset(&track.id);
        active_index(&lyr.lines, lyr.synced, time).map(|i| lyr.lines[i].text.clone())
    } else {
        None
    };
    rsx! {
        if let Some(line) = line {
            p { class: "mini-artist mini-lyric", title: "{line}", "{line}" }
        } else {
            p { class: "mini-artist", ArtistLink { track: track.clone() } }
        }
    }
}
