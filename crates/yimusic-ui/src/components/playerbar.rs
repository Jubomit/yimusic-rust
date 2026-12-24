use dioxus::prelude::*;

use crate::components::shared::{ArtistLink, CoverImage};
use crate::components::trackmenu::TrackMenuCtx;
use crate::icons::{self, Icon};
use crate::state::{format_time, Player, Repeat};
use crate::timeline::use_timeline_drag;

#[component]
pub fn PlayerBar() -> Element {
    let mut player = use_context::<Player>();
    let track = player.current.read().clone();
    let playing = *player.playing.read();
    let repeat = *player.repeat.read();
    let shuffle = *player.shuffle.read();
    let rate = *player.rate.read();
    let menu = use_context::<TrackMenuCtx>();
    let menu_track = track.clone();
    let vol = player.shown_volume();
    let vol_pct = (vol * 100.0).round();
    let has_track = !track.id.is_empty();
    let title = if *player.buffering.read() {
        format!("{} (carregando…)", track.title)
    } else {
        track.title.clone()
    };
    let volume_icon = if *player.muted.read() || vol == 0.0 {
        icons::VOLUME_X
    } else if vol < 0.5 {
        icons::VOLUME1
    } else {
        icons::VOLUME2
    };
    let tool_class = |on: bool| {
        if on {
            "icon-btn tool-icon-btn active"
        } else {
            "icon-btn tool-icon-btn"
        }
    };
    let (show_lyr, show_eq, show_q) = (
        *player.show_lyrics.read(),
        *player.show_equalizer.read(),
        *player.show_queue.read(),
    );
    let video = *player.video_open.read();
    let ad = *player.ad.read();
    let skippable = *player.skippable.read();
    let thumb_class = if playing {
        "player-thumb playing"
    } else {
        "player-thumb"
    };
    let live = if has_track {
        format!("Tocando agora: {} — {}", track.title, track.artist)
    } else {
        String::new()
    };

    rsx! {
        footer { class: "playerbar",
            span { class: "sr-only", role: "status", "aria-live": "polite", "aria-atomic": "true", "{live}" }
            PlayerTimeline {}

            // Clique abre "Tocando agora"; clique direito abre o menu da faixa (como nas listas).
            // Botões e o link do artista param a propagação, então não disparam isto.
            div { class: if has_track { "player-track-info has-track" } else { "player-track-info" },
                onclick: move |_| if has_track && !video { player.show_now_playing.set(true) },
                oncontextmenu: move |e| menu.open_now(&menu_track, &e),
                div { class: "player-thumb-wrapper",
                    CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: thumb_class }
                    button { class: "thumb-expand-btn", disabled: video, title: "Tocando agora (tela cheia)", "aria-label": "Abrir tela cheia de tocando agora", onclick: move |e| { e.stop_propagation(); player.show_now_playing.set(true) },
                        Icon { svg: icons::MAXIMIZE2, size: 13 }
                    }
                }
                for id in [track.id.clone()] {
                div { class: "player-meta", key: "{id}",
                    div { class: "track-title-row",
                        span { class: "player-title", title: "{track.title}", "{title}" }
                    }
                    div { class: "track-artist-row",
                        if ad {
                            span { class: "player-artist", role: "status", "Anúncio do YouTube" }
                            if skippable {
                                button {
                                    r#type: "button",
                                    class: "btn btn--primary btn--sm skip-ad-btn",
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        player.skip_ad();
                                    },
                                    "Pular anúncio"
                                }
                            }
                        } else {
                            ArtistLink { track: track.clone(), class: "player-artist" }
                        }
                    }
                }
                }
            }

            div { class: "player-controls-container",
                div { class: "player-buttons-row",
                    button {
                        class: if shuffle { "icon-btn icon-btn--active ctrl-btn" } else { "icon-btn ctrl-btn" },
                        title: if shuffle { "Ordem Aleatória: Ativa" } else { "Ativar Ordem Aleatória" },
                        "aria-label": if shuffle { "Desativar ordem aleatória" } else { "Ativar ordem aleatória" },
                        "aria-pressed": "{shuffle}",
                        onclick: move |_| player.toggle_shuffle(),
                        Icon { svg: icons::SHUFFLE, size: 20 }
                    }
                    button { class: "icon-btn ctrl-btn", title: "Faixa Anterior", "aria-label": "Faixa anterior", onclick: move |_| player.prev_track(),
                        Icon { svg: icons::SKIP_BACK, size: 20 }
                    }
                    button {
                        class: if playing { "main-play-btn is-playing" } else { "main-play-btn" },
                        title: if playing { "Pausar (Espaço)" } else { "Reproduzir (Espaço)" },
                        "aria-label": if playing { "Pausar" } else { "Reproduzir" },
                        onclick: move |_| player.toggle_play(),
                        // Os dois ícones ficam no DOM, empilhados; a classe `is-playing`
                        // faz o crossfade via transition (interrompível em cliques rápidos).
                        Icon { svg: icons::PLAY, size: 24, fill: "currentColor", stroke_width: 0.0, class: "pp-icon play-icon" }
                        Icon { svg: icons::PAUSE, size: 24, stroke_width: 3.0, class: "pp-icon pause-icon" }
                    }
                    button { class: "icon-btn ctrl-btn", title: "Próxima Faixa", "aria-label": "Próxima faixa", onclick: move |_| player.next_track(false),
                        Icon { svg: icons::SKIP_FORWARD, size: 20 }
                    }
                    button {
                        class: if repeat != Repeat::Off { "icon-btn icon-btn--active ctrl-btn" } else { "icon-btn ctrl-btn" },
                        title: match repeat { Repeat::One => "Repetir Faixa Atual", Repeat::All => "Repetir Todas", Repeat::Off => "Repetição Desativada" },
                        "aria-label": match repeat { Repeat::One => "Repetir a faixa atual", Repeat::All => "Repetir todas as faixas", Repeat::Off => "Ativar repetição" },
                        "aria-pressed": "{repeat != Repeat::Off}",
                        onclick: move |_| player.set_repeat(repeat.next()),
                        Icon { svg: if repeat == Repeat::One { icons::REPEAT1 } else { icons::REPEAT }, size: 20 }
                    }
                }
            }

            div { class: "player-tools-group",
                PlayerTime {}
                if (rate - 1.0).abs() > f64::EPSILON {
                    button {
                        r#type: "button",
                        class: "icon-btn tool-icon-btn rate-chip",
                        title: "Velocidade {rate}× — clique para voltar a 1×",
                        "aria-label": "Velocidade de reprodução {rate}×, clique para voltar a 1×",
                        onclick: move |_| player.set_rate(1.0),
                        "{rate}×"
                    }
                }
                button { class: tool_class(show_lyr), title: "Letras", "aria-label": "Letras sincronizadas", disabled: video, "aria-pressed": "{show_lyr}", onclick: move |_| player.show_lyrics.set(!show_lyr),
                    Icon { svg: icons::MIC2, size: 20 }
                }
                button { class: tool_class(show_eq), title: "Equalizador", "aria-label": "Equalizador", disabled: video, "aria-pressed": "{show_eq}", onclick: move |_| player.show_equalizer.set(!show_eq),
                    Icon { svg: icons::SLIDERS_HORIZONTAL, size: 20 }
                }
                button { class: tool_class(show_q), title: "Fila de Reprodução", "aria-label": "Fila de reprodução", "aria-pressed": "{show_q}", onclick: move |_| player.show_queue.set(!show_q),
                    Icon { svg: icons::LIST_MUSIC, size: 20 }
                }
                div { class: "volume-slider-box",
                    button {
                        class: "icon-btn",
                        title: if *player.muted.read() { "Desmutar" } else { "Mutar" },
                        "aria-label": if *player.muted.read() { "Desmutar" } else { "Mutar" },
                        "aria-pressed": "{*player.muted.read()}",
                        onclick: move |_| player.toggle_mute(),
                        Icon { svg: volume_icon, size: 20 }
                    }
                    input {
                        r#type: "range",
                        min: "0",
                        max: "1",
                        step: "0.01",
                        value: "{vol}",
                        class: "volume-slider",
                        "aria-label": "Volume",
                        "aria-valuetext": "{vol_pct}%",
                        title: "{vol_pct}%",
                        style: "--volume-percent: {vol * 100.0}%;",
                        oninput: move |e| {
                            if let Ok(v) = e.value().parse::<f64>() {
                                player.preview_volume(v);
                            }
                        },
                        onchange: move |_| player.commit_volume(),
                        onkeydown: move |e| {
                            if !e.modifiers().shift() { return; }
                            let delta = match e.key() {
                                Key::ArrowRight | Key::ArrowUp => 0.05,
                                Key::ArrowLeft | Key::ArrowDown => -0.05,
                                _ => return,
                            };
                            e.prevent_default();
                            e.stop_propagation();
                            player.change_volume(vol + delta);
                        },
                    }
                }
            }
        }
    }
}

/// Isola o relógio de reprodução: `current_time` muda ~4×/s e antes forçava o
/// diff da PlayerBar inteira.
#[component]
fn PlayerTimeline() -> Element {
    let mut player = use_context::<Player>();
    let duration = *player.duration.read();
    let current_time = *player.current_time.read();
    let drag = use_timeline_drag(true);
    let shown_time = drag.shown(current_time);
    let progress = if duration > 0.0 {
        shown_time / duration * 100.0
    } else {
        0.0
    };
    let tooltip = drag.drag_time.read().filter(|_| duration > 0.0);
    rsx! {
            div {
                class: "timeline-track-wrapper",
                role: "slider",
                tabindex: "0",
                "aria-label": "Posição na faixa",
                "aria-valuemin": "0",
                "aria-valuemax": "{duration.round()}",
                "aria-valuenow": "{current_time.round()}",
                "aria-valuetext": "{format_time(current_time)} de {format_time(duration)}",
                onpointerenter: move |e| drag.enter(&e),
                onpointerdown: move |e| drag.down(&e, duration),
                onpointermove: move |e| drag.moved(&e, duration),
                onpointerup: move |e| drag.up(&e, duration, |t| player.seek_to(t)),
                onpointercancel: move |_| drag.cancel(),
                onpointerleave: move |_| drag.leave(),
                onkeydown: move |e| {
                    if duration <= 0.0 { return; }
                    let step = if e.modifiers().shift() { 15.0 } else { 5.0 };
                    let t = match e.key() {
                        Key::ArrowRight => current_time + step,
                        Key::ArrowLeft => current_time - step,
                        Key::Home => 0.0,
                        Key::End => duration - 1.0,
                        _ => return,
                    };
                    e.prevent_default();
                    e.stop_propagation();
                    player.seek_to(t.clamp(0.0, (duration - 1.0).max(0.0)));
                },
                div { class: "timeline-track-bg",
                    div { class: "timeline-progress-fill", style: "transform: scaleX({progress / 100.0});" }
                    div { class: "timeline-scrubber-handle", style: "left: {progress}%;" }
                    if let Some(t) = tooltip {
                        div { class: "timeline-tooltip", style: "left: {t / duration * 100.0}%;", "{format_time(t)}" }
                    }
                }
            }
    }
}

#[component]
fn PlayerTime() -> Element {
    let player = use_context::<Player>();
    let duration = *player.duration.read();
    if duration <= 0.0 {
        return rsx! {};
    }
    rsx! {
        span { class: "time-display",
            "{format_time(*player.current_time.read())} de {format_time(duration)}"
        }
    }
}
