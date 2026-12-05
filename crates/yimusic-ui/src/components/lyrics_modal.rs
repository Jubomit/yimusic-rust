use std::rc::Rc;

use dioxus::prelude::*;
use yimusic_types::LyricLine;

use crate::components::shared::CoverImage;
use crate::dom::{self, ModalA11y};
use crate::icons::{self, Icon};
use crate::lyrics::{active_index, format_offset, FONT_MAX, FONT_MIN, OFFSET_STEP};
use crate::state::Player;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportedLyrics {
    format: String,
    file_name: String,
    content: String,
}

const DIALOG_ID: &str = "lyrics-dialog";
const BODY_ID: &str = "lyrics-body";

#[component]
pub fn LyricsModal() -> Element {
    let mut player = use_context::<Player>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let track = player.current.read().clone();
    let lyr = player.lyrics.read().clone();
    let ready = lyr.id == track.id;
    let lines = if ready {
        lyr.lines.clone()
    } else {
        Rc::new(Vec::new())
    };
    let synced = ready && lyr.synced;
    let loading = !track.id.is_empty() && (!ready || lyr.loading);
    let offset = player.lyric_offset(&track.id);
    let font = *player.lyrics_font.read();

    // Fica no backdrop: o fundo e as linhas (brilho da ativa, ponto "cantando") herdam.
    // Sem cor da faixa, o CSS usa o fallback de `--ambient-color`.
    let ambient = if track.color.is_empty() {
        String::new()
    } else {
        format!(" --ambient-color: {};", track.color)
    };
    let (id1, id2, id3) = (track.id.clone(), track.id.clone(), track.id.clone());
    let mut exporting = use_signal(|| false);
    let toasts = use_context::<crate::toast::Toasts>();
    let export_track = track.clone();
    let body_lines = lines.clone();
    let body_track = track.id.clone();
    let bg_image = crate::components::shared::css_image_url(&track.cover);
    rsx! {
        div {
            id: DIALOG_ID,
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Letras",
            class: "lyrics-modal-backdrop animate-fade-in",
            style: "--lyrics-font-size: {font}px;{ambient}",
            onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || player.show_lyrics.set(false)))),
            div { class: "lyrics-ambient-bg", style: "background-image: {bg_image};" }
            div { class: "lyrics-ambient-overlay" }
            header { class: "lyrics-header",
                div { class: "lyrics-track-info",
                    CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: "lyrics-thumb" }
                    div { class: "lyrics-info-text",
                        span { class: "lyrics-title", "{track.title}" }
                        span { class: "lyrics-artist", "{track.artist} • {track.album}" }
                    }
                }
                div { class: "lyrics-header-actions",
                    if !lines.is_empty() {
                        div { class: "lyrics-fontsize", role: "group", "aria-label": "Tamanho da fonte das letras",
                            Icon { svg: icons::A_LARGE_SMALL, size: 15 }
                            input {
                                r#type: "range",
                                min: "{FONT_MIN}",
                                max: "{FONT_MAX}",
                                step: "1",
                                value: "{font}",
                                oninput: move |e| {
                                    if let Ok(v) = e.value().parse::<f64>() {
                                        player.set_lyrics_font(v);
                                    }
                                },
                                "aria-label": "Tamanho da fonte das letras",
                                "aria-valuetext": "{font} pixels",
                                title: "Tamanho da fonte: {font}px",
                            }
                            span { class: "lyrics-fontsize-value", "{font}" }
                        }
                    }
                    if synced {
                        div { class: "lyrics-offset", role: "group", "aria-label": "Ajustar sincronia da letra",
                            button { r#type: "button", title: "Letra atrasada (−0,25 s)", "aria-label": "Atrasar a letra em 0,25 segundos", onclick: move |_| player.change_lyric_offset(&id1, offset - OFFSET_STEP), "−" }
                            button {
                                r#type: "button",
                                class: "lyrics-offset-value",
                                title: "Zerar ajuste",
                                "aria-label": "Zerar ajuste de sincronia",
                                disabled: offset == 0.0,
                                onclick: move |_| player.change_lyric_offset(&id2, 0.0),
                                "{format_offset(offset)}"
                            }
                            button { r#type: "button", title: "Letra adiantada (+0,25 s)", "aria-label": "Adiantar a letra em 0,25 segundos", onclick: move |_| player.change_lyric_offset(&id3, offset + OFFSET_STEP), "+" }
                        }
                    }
                    div { class: "karaoke-badge",
                        Icon { svg: icons::SPARKLES, size: 14, class: "sparkle-icon" }
                        span { if synced { "SINCRONIZAÇÃO EM TEMPO REAL" } else { "LETRA" } }
                    }
                    if !track.id.is_empty() && !lines.is_empty() {
                        button {
                            r#type: "button",
                            class: "icon-btn lyrics-export-btn",
                            disabled: exporting(),
                            title: if synced { "Exportar letra sincronizada (.lrc)" } else { "Exportar letra (.txt)" },
                            "aria-label": if synced { "Exportar letra sincronizada (.lrc)" } else { "Exportar letra (.txt)" },
                            onclick: move |_| {
                                if *exporting.peek() {
                                    return;
                                }
                                exporting.set(true);
                                let t = export_track.clone();
                                spawn(async move {
                                    let args = serde_json::json!({ "videoId": t.id, "title": t.title, "artist": t.artist, "offset": offset });
                                    match crate::bridge::invoke::<_, Option<ExportedLyrics>>("downloads_export_lyrics", &args).await {
                                        Ok(Some(f)) => {
                                            let mime = if f.format == "lrc" { "application/x-lrc" } else { "text/plain" };
                                            match crate::playlist_io::download_text(&f.file_name, &f.content, mime) {
                                                Ok(()) => toasts.show(
                                                    format!("Letra exportada ({})", if f.format == "lrc" { ".lrc sincronizada" } else { ".txt" }),
                                                    crate::toast::Kind::Success,
                                                ),
                                                Err(_) => toasts.show("Não foi possível baixar a letra", crate::toast::Kind::Error),
                                            }
                                        }
                                        Ok(None) => toasts.show("Nenhuma letra disponível para esta faixa.", crate::toast::Kind::Error),
                                        Err(e) => toasts.show(
                                            if e.message.is_empty() { "Não foi possível exportar a letra".to_owned() } else { e.message },
                                            crate::toast::Kind::Error,
                                        ),
                                    }
                                    exporting.set(false);
                                });
                            },
                            if exporting() {
                                Icon { svg: icons::LOADER2, size: 16, class: "animate-spin" }
                            } else {
                                Icon { svg: icons::DOWNLOAD, size: 16 }
                            }
                        }
                    }
                    button { class: "icon-btn lyrics-close-btn", title: "Fechar Letras", "aria-label": "Fechar letras", onclick: move |_| player.show_lyrics.set(false),
                        Icon { svg: icons::X, size: 20 }
                    }
                }
            }
            main { class: "lyrics-body custom-scrollbar", id: BODY_ID,
                div { class: "lyrics-content-wrapper",
                    if lines.is_empty() {
                        div { class: "no-lyrics-state",
                            Icon { svg: icons::MUSIC, size: 48 }
                            p {
                                if loading {
                                    "Buscando letra..."
                                } else if !track.id.is_empty() {
                                    "Nenhuma letra disponível para esta faixa."
                                } else {
                                    "Nenhuma faixa em reprodução."
                                }
                            }
                            if !loading && !track.id.is_empty() {
                                span { "Aproveite a melodia instrumental!" }
                            }
                        }
                    } else {
                        LyricsLines { lines: body_lines.clone(), synced, offset, track_id: body_track.clone() }
                    }
                }
            }
        }
    }
}

/// Só esta lista lê `current_time`. O modal e o cabeçalho ficam estáveis.
#[component]
fn LyricsLines(lines: Rc<Vec<LyricLine>>, synced: bool, offset: f64, track_id: String) -> Element {
    let mut player = use_context::<Player>();
    let active = use_memo(use_reactive!(|lines, synced, offset| {
        active_index(&lines, synced, *player.current_time.read() + offset)
    }));
    use_effect(move || {
        if active().is_some() {
            dom::scroll_center(BODY_ID, ".active-line");
        }
    });
    let active = active();
    let playing = *player.playing.read();

    use_effect(use_reactive!(|track_id| {
        let _ = track_id;
        if let Some(el) = dom::element_by_id(BODY_ID) {
            el.set_scroll_top(0);
        }
    }));

    rsx! {
        for (i, line) in lines.iter().enumerate() {
            {
                let is_active = Some(i) == active;
                let class = if !synced {
                    "lyrics-line upcoming-line"
                } else if is_active {
                    "lyrics-line active-line"
                } else if active.is_some_and(|a| i < a) {
                    "lyrics-line past-line"
                } else {
                    "lyrics-line upcoming-line"
                };
                let at = line.time;
                rsx! {
                    p {
                        key: "{i}",
                        class,
                        title: if synced { "Clique para pular para esta estrofe" },
                        onclick: move |_| {
                            if synced {
                                player.seek_to((at - offset).max(0.0));
                            }
                        },
                        span { class: "line-text", "{line.text}" }
                        if is_active && playing {
                            span { class: "singing-indicator",
                                span { class: "singing-dot dot-1" }
                                span { class: "singing-dot dot-2" }
                                span { class: "singing-dot dot-3" }
                            }
                        }
                    }
                }
            }
        }
    }
}
