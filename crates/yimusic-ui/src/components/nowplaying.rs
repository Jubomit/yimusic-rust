use std::rc::Rc;

use dioxus::prelude::*;
use yimusic_types::{LyricLine, Track};

use crate::components::motion::{CoverSwap, Disc};
use crate::components::shared::{ArtistLink, CoverImage};
use crate::components::trackmenu::TrackMenuCtx;
use crate::dom::{self, ModalA11y};
use crate::icons::{self, Icon};
use crate::lyrics::active_index;
use crate::state::{format_time, Player, Repeat};
use crate::timeline::use_timeline_drag;
use crate::userdata::UserData;

const DIALOG_ID: &str = "now-playing-dialog";
const NEAR: usize = 3;
const SHORT_LYRICS: usize = 6;
const LYRICS_ID: &str = "np-lyrics";
const RATE_STEPS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

fn upcoming(queue: &[Track], index: usize) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    queue
        .iter()
        .cycle()
        .skip(index)
        .take(queue.len())
        .filter(|t| seen.insert(t.id.clone()))
        .take(NEAR)
        .cloned()
        .collect()
}

pub fn next_rate(current: f64) -> f64 {
    RATE_STEPS
        .iter()
        .position(|r| (r - current).abs() < 1e-9)
        .map_or(1.0, |i| RATE_STEPS[(i + 1) % RATE_STEPS.len()])
}

#[component]
pub fn NowPlaying() -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let menu = use_context::<TrackMenuCtx>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let track = player.current.read().clone();
    let playing = *player.playing.read();
    let repeat = *player.repeat.read();
    let shuffle = *player.shuffle.read();
    let liked = data.is_liked(&track.id);
    let heart_fill = if liked { "currentColor" } else { "none" };
    let vol = player.shown_volume();
    let vol_icon = if vol == 0.0 {
        icons::VOLUME_X
    } else if vol < 0.5 {
        icons::VOLUME1
    } else {
        icons::VOLUME2
    };
    let lyr = player.lyrics.read().clone();
    let ready = lyr.id == track.id;
    let lines = if ready {
        lyr.lines.clone()
    } else {
        Default::default()
    };
    let synced = ready && lyr.synced;
    let offset = player.lyric_offset(&track.id);
    let font = *player.lyrics_font.read();
    let cover_ok = !track.cover.is_empty();
    let spin = *player.cover_spin.read();
    let wrap_class = match (playing, spin && cover_ok) {
        (true, true) => "np-cover-wrap sleeve playing spin",
        (true, false) => "np-cover-wrap sleeve playing",
        (false, true) => "np-cover-wrap sleeve spin",
        (false, false) => "np-cover-wrap sleeve",
    };
    let has_track = !track.id.is_empty();
    let loading = has_track && (!ready || lyr.loading);

    let (t1, t2, more) = (track.clone(), track.clone(), track.clone());
    let near = upcoming(&player.queue.read(), *player.index.read());
    let pct = (vol * 100.0).round();
    rsx! {
        div {
            id: DIALOG_ID,
            class: "np-backdrop",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Tocando agora",
            onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || player.show_now_playing.set(false)))),
            header { class: "np-top",
                button { class: "btn np-close", title: "Fechar (Esc)", "aria-label": "Fechar Tocando agora", onclick: move |_| player.show_now_playing.set(false),
                    Icon { svg: icons::X, size: 20 }
                    span { "Fechar" }
                }
                div { class: "np-top-actions",
                    button {
                        class: if liked { "icon-btn np-btn liked" } else { "icon-btn np-btn" },
                        title: if liked { "Remover dos favoritos" } else { "Favoritar" },
                        "aria-label": if liked { "Remover {track.title} dos favoritos" } else { "Favoritar {track.title}" },
                        "aria-pressed": "{liked}",
                        onclick: move |_| data.toggle_like(&t1),
                        Icon { svg: icons::HEART, size: 22, fill: heart_fill }
                    }
                    button { class: "icon-btn np-btn", title: "Adicionar à playlist", "aria-label": "Adicionar à playlist", disabled: track.id.is_empty(), onclick: move |_| menu.open_add_to_playlist(&t2),
                        Icon { svg: icons::LIST_PLUS, size: 22 }
                    }
                    button { class: "icon-btn np-btn", title: "Fila de Reprodução", "aria-label": "Fila de reprodução", onclick: move |_| player.show_queue.set(true),
                        Icon { svg: icons::LIST_MUSIC, size: 22 }
                    }
                    button { class: "icon-btn np-btn", title: "Mais ações", "aria-label": "Mais ações", "aria-haspopup": "menu", disabled: !has_track, onclick: move |e| menu.open_now(&more, &e),
                        Icon { svg: icons::ELLIPSIS, size: 22 }
                    }
                }
            }
            div { class: "np-layout",
                div { class: "{wrap_class}",
                    if cover_ok {
                        Disc { spinning: spin, playing }
                    }
                    CoverSwap { id: track.id.clone(), src: track.cover.clone(), alt: track.title.clone(), class: "np-cover sleeve-cover" }
                }
                NpLyrics { lines: lines.clone(), synced, offset, track_id: track.id.clone(), font, loading, has_track }
            }
            footer { class: "np-bottom",
                NpSeek {}
                for id in [track.id.clone()] {
                div { class: "np-meta", key: "{id}",
                    h1 { class: "np-title", title: "{track.title}", "{track.title}" }
                    p { class: "np-artist", ArtistLink { track: track.clone() }
                        if !track.album.is_empty() {
                            span { class: "np-album", ", {track.album}" }
                        }
                    }
                }
                }
                div { class: "np-controls",
                    button { class: if shuffle { "icon-btn np-btn toggle-on" } else { "icon-btn np-btn" }, title: "Aleatório", "aria-label": if shuffle { "Desativar ordem aleatória" } else { "Ativar ordem aleatória" }, "aria-pressed": "{shuffle}", onclick: move |_| player.toggle_shuffle(),
                        Icon { svg: icons::SHUFFLE, size: 22 }
                    }
                    button { class: "icon-btn np-btn", title: "Anterior", "aria-label": "Faixa anterior", onclick: move |_| player.prev_track(), Icon { svg: icons::SKIP_BACK, size: 26 } }
                    button { class: if playing { "np-play is-playing" } else { "np-play" }, title: if playing { "Pausar" } else { "Reproduzir" }, "aria-label": if playing { "Pausar" } else { "Reproduzir" }, onclick: move |_| player.toggle_play(),
                        Icon { svg: icons::PLAY, size: 32, fill: "currentColor", stroke_width: 0.0, class: "pp-icon play-icon" }
                        Icon { svg: icons::PAUSE, size: 32, stroke_width: 3.0, class: "pp-icon pause-icon" }
                    }
                    button { class: "icon-btn np-btn", title: "Próxima", "aria-label": "Próxima faixa", onclick: move |_| player.next_track(false), Icon { svg: icons::SKIP_FORWARD, size: 26 } }
                    button { class: if repeat != Repeat::Off { "icon-btn np-btn toggle-on" } else { "icon-btn np-btn" }, title: match repeat { Repeat::One => "Repetir faixa atual", Repeat::All => "Repetir todas", Repeat::Off => "Repetição desativada" }, "aria-label": match repeat { Repeat::One => "Repetir a faixa atual", Repeat::All => "Repetir todas as faixas", Repeat::Off => "Ativar repetição" }, "aria-pressed": "{repeat != Repeat::Off}", onclick: move |_| player.set_repeat(repeat.next()),
                        Icon { svg: if repeat == Repeat::One { icons::REPEAT1 } else { icons::REPEAT }, size: 22 }
                    }
                }
                div { class: "np-extra",
                    div { class: "np-volume",
                        button { class: "icon-btn np-btn", title: if *player.muted.read() { "Desmutar" } else { "Mutar" }, "aria-label": if *player.muted.read() { "Desmutar" } else { "Mutar" }, "aria-pressed": "{*player.muted.read()}", onclick: move |_| player.toggle_mute(),
                            Icon { svg: vol_icon, size: 20 }
                        }
                        input {
                            r#type: "range",
                            min: "0",
                            max: "1",
                            step: "0.01",
                            value: "{vol}",
                            class: "volume-slider",
                            "aria-label": "Volume",
                            "aria-valuetext": "{pct}%",
                            title: "{pct}%",
                            style: "--volume-percent: {vol * 100.0}%;",
                            oninput: move |e| {
                                if let Ok(v) = e.value().parse::<f64>() {
                                    player.preview_volume(v);
                                }
                            },
                            onchange: move |_| player.commit_volume(),
                        }
                    }
                    if near.len() > 1 {
                        div { class: "np-near", role: "group", "aria-label": "Nesta fila",
                            for (i, t) in near.into_iter().enumerate() {
                                {
                                    let target = t.clone();
                                    rsx! {
                                        button {
                                            key: "{t.id}",
                                            r#type: "button",
                                            class: if i == 0 { "np-near-item current" } else { "np-near-item" },
                                            title: "{t.title}",
                                            "aria-label": "Tocar {t.title}",
                                            "aria-pressed": "{i == 0}",
                                            onclick: move |_| if i > 0 {
                                                let queue = player.queue.peek().clone();
                                                player.play_track(&target, &queue);
                                            },
                                            CoverImage { src: t.cover.clone(), alt: "" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn NpSeek() -> Element {
    let mut player = use_context::<Player>();
    let duration = *player.duration.read();
    let current = *player.current_time.read();
    let drag = use_timeline_drag(false);
    let shown = drag.shown(current);
    let progress = if duration > 0.0 {
        shown / duration * 100.0
    } else {
        0.0
    };
    rsx! {
        div { class: "np-seek",
            span { class: "np-time", "{format_time(shown)}" }
            div {
                class: "np-seek-track",
                role: "slider",
                tabindex: "0",
                "aria-label": "Posição na faixa",
                "aria-valuemin": "0",
                "aria-valuemax": "{duration.round()}",
                "aria-valuenow": "{current.round()}",
                "aria-valuetext": "{format_time(current)} de {format_time(duration)}",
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
                        Key::ArrowRight => current + step,
                        Key::ArrowLeft => current - step,
                        Key::Home => 0.0,
                        Key::End => duration - 1.0,
                        _ => return,
                    };
                    e.prevent_default();
                    e.stop_propagation();
                    player.seek_to(t.clamp(0.0, (duration - 1.0).max(0.0)));
                },
                div { class: "np-seek-fill", style: "transform: scaleX({progress / 100.0});" }
            }
            span { class: "np-time", "{format_time(duration)}" }
        }
    }
}

#[component]
fn NpLyrics(
    lines: Rc<Vec<LyricLine>>,
    synced: bool,
    offset: f64,
    track_id: String,
    font: f64,
    loading: bool,
    has_track: bool,
) -> Element {
    let mut player = use_context::<Player>();
    let active = use_memo(use_reactive!(|lines, synced, offset| {
        active_index(&lines, synced, *player.current_time.read() + offset)
    }));
    use_effect(move || {
        if active().is_some() {
            dom::scroll_center(LYRICS_ID, ".np-line.active");
        }
    });
    let active = active();

    use_effect(use_reactive!(|track_id| {
        let _ = track_id;
        if let Some(el) = dom::element_by_id(LYRICS_ID) {
            el.set_scroll_top(0);
        }
    }));

    rsx! {
        aside { class: if synced && lines.len() <= SHORT_LYRICS { "np-lyrics short custom-scrollbar" } else { "np-lyrics custom-scrollbar" }, id: LYRICS_ID, style: "--lyrics-font-size: {font}px;",
            if lines.is_empty() {
                div { class: "np-no-lyrics",
                    Icon { svg: icons::MUSIC, size: 40 }
                    p {
                        if has_track && loading {
                            "Buscando letra..."
                        } else if has_track {
                            "Nenhuma letra disponível."
                        } else {
                            "Nenhuma faixa em reprodução."
                        }
                    }
                }
            } else {
                for (i, line) in lines.iter().enumerate() {
                    {
                        let class = if !synced {
                            "np-line plain"
                        } else if Some(i) == active {
                            "np-line active"
                        } else if active.is_some_and(|a| i < a) {
                            "np-line past"
                        } else {
                            "np-line"
                        };
                        let at = line.time;
                        rsx! {
                            p {
                                key: "{i}",
                                class,
                                onclick: move |_| {
                                    if synced {
                                        player.seek_to((at - offset).max(0.0));
                                    }
                                },
                                "{line.text}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upcoming_wraps_without_repeating() {
        let t = |id: &str| Track {
            id: id.into(),
            ..Track::default()
        };
        let q = [t("a"), t("b"), t("a"), t("c")];
        let ids: Vec<String> = upcoming(&q, 3).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["c", "a", "b"]);
        assert!(upcoming(&[], 0).is_empty());
    }

    #[test]
    fn rate_cycles() {
        assert_eq!(super::next_rate(1.0), 1.25);
        assert_eq!(super::next_rate(2.0), 0.5);
        assert_eq!(super::next_rate(1.1), 1.0);
    }
}
