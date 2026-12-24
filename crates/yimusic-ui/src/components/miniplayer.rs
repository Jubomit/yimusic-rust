use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use crate::bridge;
use crate::components::playerbar::AdNotice;
use crate::components::shared::{ArtistLink, CoverImage};
use crate::dom::sleep_ms;
use crate::icons::{self, Icon};
use crate::lyrics::active_index;
use crate::state::{format_time, Player};
use crate::timeline::use_timeline_drag;
use crate::userdata::UserData;

const CLOSE_MS: i32 = 200;

pub fn set_mini(mut player: Player, on: bool) {
    let on = on && !*player.video_open.peek() && !player.current.peek().id.is_empty();
    player.mini.set(on);
    dioxus::core::spawn_forever(async move {
        // Alinha a UI ao estado real da janela: se o backend recusar (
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
    let track = player.current.read().clone();
    let playing = *player.playing.read();
    let liked = data.is_liked(&track.id);
    let has = !track.id.is_empty();
    let ad = *player.ad.read();
    let heart_fill = if liked { "currentColor" } else { "none" };
    let t1 = track.clone();

    rsx! {
        div { class: "mini-player-overlay is-native-window",
            div { class: "mini-player-card",
                div { class: "mini-thumb-wrap", "data-tauri-drag-region": "true", ondoubleclick: move |_| set_mini(player, false),
                    CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: "mini-thumb" }
                }
                div { class: "mini-side",
                div { class: "mini-topbar", "data-tauri-drag-region": "true", ondoubleclick: move |_| set_mini(player, false),
                    div { class: "mini-top-actions", ondoubleclick: move |e| e.stop_propagation(),
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: "Abrir janela completa",
                            "aria-label": "Abrir janela completa",
                            onclick: move |_| set_mini(player, false),
                            Icon { svg: icons::SQUARE, size: 14 }
                        }
                        button {
                            r#type: "button",
                            class: "mini-icon-btn",
                            title: "Fechar mini player",
                            "aria-label": "Fechar mini player",
                            onclick: move |_| {
                                set_mini(player, false);
                                spawn_forever(async move {
                                    sleep_ms(CLOSE_MS).await;
                                    let _ = bridge::invoke0::<()>("window_minimize").await;
                                });
                            },
                            Icon { svg: icons::X, size: 16 }
                        }
                    }
                }
                div { class: "mini-body",
                    div { class: "mini-details",
                        h4 { class: "mini-title", title: "{track.title}", "{track.title}" }
                        if ad {
                            div { class: "mini-artist mini-ad", AdNotice {} }
                        } else {
                            MiniLyric { track: track.clone() }
                        }
                        div { class: "mini-controls-row",
                            button { r#type: "button", class: "mini-ctrl-btn", title: "Anterior", "aria-label": "Faixa anterior", onclick: move |_| player.prev_track(),
                                Icon { svg: icons::SKIP_BACK, size: 19 }
                            }
                            button {
                                r#type: "button",
                                class: if playing { "mini-play-btn is-playing" } else { "mini-play-btn" },
                                title: if playing { "Pausar" } else { "Tocar" },
                                "aria-label": if playing { "Pausar" } else { "Tocar" },
                                onclick: move |_| player.toggle_play(),
                                Icon { svg: icons::PLAY, size: 20, fill: "currentColor", stroke_width: 0.0, class: "pp-icon play-icon" }
                                Icon { svg: icons::PAUSE, size: 20, stroke_width: 3.0, class: "pp-icon pause-icon" }
                            }
                            button { r#type: "button", class: "mini-ctrl-btn", title: "Próxima", "aria-label": "Próxima faixa", onclick: move |_| player.next_track(false),
                                Icon { svg: icons::SKIP_FORWARD, size: 19 }
                            }
                            button {
                                r#type: "button",
                                class: if liked { "mini-ctrl-btn liked" } else { "mini-ctrl-btn" },
                                title: if liked { "Remover das curtidas" } else { "Curtir" },
                                "aria-label": if liked { "Remover das curtidas" } else { "Curtir" },
                                "aria-pressed": "{liked}",
                                disabled: !has,
                                onclick: move |_| data.toggle_like(&t1),
                                Icon { svg: icons::HEART, size: 19, fill: heart_fill }
                            }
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
            div { class: "mini-progress-fill", style: "transform: scaleX({progress / 100.0});" }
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
