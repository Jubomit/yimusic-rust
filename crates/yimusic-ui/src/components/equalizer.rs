use dioxus::prelude::*;

use crate::dom::ModalA11y;
use crate::eq::PRESETS;
use crate::icons::{self, Icon};
use crate::state::Player;
use crate::toast::{Kind, Toasts};

const BANDS: [(&str, &str); 5] = [
    ("60 Hz", "Sub-Grave"),
    ("250 Hz", "Grave / Corpo"),
    ("1 kHz", "Médios"),
    ("4 kHz", "Clareza"),
    ("14 kHz", "Agudos / Ar"),
];
const DIALOG_ID: &str = "equalizer-dialog";
const W: f64 = 420.0;
const H: f64 = 112.0;

pub fn format_db(v: f64) -> String {
    let r = (v * 2.0).round() / 2.0;
    if r > 0.0 {
        format!("+{r} dB")
    } else {
        format!("{} dB", r + 0.0)
    }
}

fn band_x(i: usize) -> f64 {
    i as f64 / 4.0 * (W - 40.0) + 20.0
}

#[component]
pub fn EqualizerModal() -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut saving = use_signal(|| false);
    let mut name = use_signal(String::new);
    let eq = player.eq.read().clone();
    let points: Vec<(f64, f64)> = eq
        .gains
        .iter()
        .enumerate()
        .map(|(i, g)| (band_x(i), H - 18.0 - (g + 12.0) / 24.0 * (H - 36.0)))
        .collect();
    let path: String = points
        .iter()
        .enumerate()
        .map(|(i, (x, y))| format!("{} {x},{y}", if i == 0 { "M" } else { "L" }))
        .collect::<Vec<_>>()
        .join(" ");
    let mut close = move || player.show_equalizer.set(false);

    rsx! {
        div { class: "eq-modal-backdrop animate-fade-in", onclick: move |_| close(),
            div {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Equalizador",
                class: "eq-modal-card glass-panel custom-scrollbar",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || player.show_equalizer.set(false)))),
                div { class: "eq-header",
                    div { class: "eq-title-wrap",
                        Icon { svg: icons::SLIDERS, size: 20 }
                        div {
                            h3 { "Equalizador DSP de Alta Precisão" }
                            p { "Processamento de sinal de áudio em tempo real (Web Audio API)" }
                        }
                    }
                    button { class: "eq-close-btn", title: "Fechar Equalizador", "aria-label": "Fechar Equalizador", onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "eq-curve-container",
                    div { class: "eq-curve-row",
                        div { class: "eq-y-axis", "aria-hidden": "true",
                            span { "+12 dB" }
                            span { "0 dB" }
                            span { "-12 dB" }
                        }
                        div { class: "eq-curve-plot",
                            svg { class: "eq-svg", view_box: "0 0 {W} {H}", "aria-hidden": "true",
                                line { x1: "12", y1: "18", x2: "{W - 12.0}", y2: "18", stroke: "var(--ov-10)", stroke_dasharray: "3 4" }
                                line { x1: "12", y1: "{H / 2.0}", x2: "{W - 12.0}", y2: "{H / 2.0}", stroke: "var(--ov-25)", stroke_dasharray: "4 4" }
                                line { x1: "12", y1: "{H - 18.0}", x2: "{W - 12.0}", y2: "{H - 18.0}", stroke: "var(--ov-10)", stroke_dasharray: "3 4" }
                                path { d: "{path}", fill: "none", stroke: "#ff0033", stroke_width: "3", stroke_linecap: "round", stroke_linejoin: "round" }
                                for (i, (x, y)) in points.iter().enumerate() {
                                    circle { key: "{i}", cx: "{x}", cy: "{y}", r: "5", fill: "#ffffff", stroke: "#ff0033", stroke_width: "2.5" }
                                }
                            }
                            div { class: "eq-x-axis", "aria-hidden": "true",
                                for (i, (label, _)) in BANDS.iter().enumerate() {
                                    span { key: "{label}", style: "left: {band_x(i) / W * 100.0}%;", "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "eq-preamp-row",
                    div { class: "eq-preamp-meta",
                        span { class: "eq-preamp-label", "Pré-amp" }
                        span { class: "eq-gain-val", "{format_db(eq.preamp)}" }
                    }
                    input {
                        r#type: "range",
                        min: "-12",
                        max: "12",
                        step: "0.5",
                        value: "{eq.preamp}",
                        oninput: move |e| {
                            if let Ok(v) = e.value().parse::<f64>() {
                                player.update_eq(|s| s.preamp = v.clamp(-12.0, 12.0));
                            }
                        },
                        onchange: move |_| player.commit_eq(),
                        "aria-label": "Pré-amplificador",
                        "aria-valuetext": "{format_db(eq.preamp)}",
                        class: "eq-preamp-range",
                    }
                    button {
                        r#type: "button",
                        class: "eq-preamp-zero",
                        disabled: eq.preamp == 0.0,
                        title: "Zerar pré-amp",
                        onclick: move |_| {
                            player.update_eq(|s| s.preamp = 0.0);
                            player.commit_eq();
                        },
                        "0 dB"
                    }
                }
                div { class: "eq-sliders-row",
                    for (i, (label, sub)) in BANDS.into_iter().enumerate() {
                        div { key: "{label}", class: "eq-band-col",
                            span { class: "eq-gain-val", "{format_db(eq.gains[i])}" }
                            div { class: "eq-slider-vertical-wrap",
                                input {
                                    r#type: "range",
                                    min: "-12",
                                    max: "12",
                                    step: "1",
                                    value: "{eq.gains[i]}",
                                    oninput: move |e| {
                                        if let Ok(v) = e.value().parse::<f64>() {
                                            player.update_eq(|s| s.set_gain(i, v));
                                        }
                                    },
                                    onchange: move |_| player.commit_eq(),
                                    "aria-label": "{label} ({sub})",
                                    "aria-valuetext": "{format_db(eq.gains[i])}",
                                    class: "eq-vertical-range",
                                }
                            }
                            span { class: "eq-freq-label", "{label}" }
                            span { class: "eq-sub-label", "{sub}" }
                        }
                    }
                }
                div { class: "eq-presets-section",
                    div { class: "eq-presets-header",
                        span { class: "presets-title", "PRESETS RECOMENDADOS" }
                        button {
                            r#type: "button",
                            class: "eq-save-preset-toggle",
                            "aria-expanded": "{saving()}",
                            onclick: move |_| saving.toggle(),
                            Icon { svg: icons::PLUS, size: 13 }
                            span { "Salvar preset atual" }
                        }
                    }
                    if saving() {
                        form {
                            class: "eq-save-form",
                            "data-no-media-keys": "true",
                            onsubmit: move |e| {
                                e.prevent_default();
                                let id = format!("{:x}-{:04x}", js_sys::Date::now() as u64, (js_sys::Math::random() * 65535.0) as u32);
                                let raw = name.peek().clone();
                                let mut saved = None;
                                player.update_eq(|s| saved = s.save_custom(&raw, id));
                                if let Some(n) = saved {
                                    player.commit_eq();
                                    name.set(String::new());
                                    saving.set(false);
                                    toasts.show(format!("Preset “{n}” salvo"), Kind::Success);
                                }
                            },
                            input {
                                r#type: "text",
                                value: "{name}",
                                oninput: move |e| name.set(e.value()),
                                placeholder: "Nome do preset (ex.: Fone Aberto)",
                                "aria-label": "Nome do preset personalizado",
                                maxlength: "32",
                                autofocus: true,
                            }
                            button { r#type: "submit", class: "preset-btn active", disabled: name().trim().is_empty(), "Salvar" }
                            button {
                                r#type: "button",
                                class: "preset-btn",
                                onclick: move |_| {
                                    saving.set(false);
                                    name.set(String::new());
                                },
                                "Cancelar"
                            }
                        }
                    }
                    div { class: "presets-grid",
                        for (key, label, _) in PRESETS {
                            button {
                                key: "{key}",
                                r#type: "button",
                                class: if eq.preset == key { "preset-btn active" } else { "preset-btn" },
                                "aria-pressed": "{eq.preset == key}",
                                onclick: move |_| {
                                    player.update_eq(|s| {
                                        s.apply(key);
                                    });
                                    player.commit_eq();
                                },
                                "{label}"
                            }
                        }
                    }
                    if !eq.custom.is_empty() {
                        div { class: "eq-custom-presets-block",
                            span { class: "presets-title", "MEUS PRESETS" }
                            div { class: "presets-grid",
                                for cp in eq.custom.iter().cloned() {
                                    {
                                        let key = format!("user:{}", cp.id);
                                        let active = eq.preset == key;
                                        let (id, n) = (cp.id.clone(), cp.name.clone());
                                        rsx! {
                                            div { key: "{cp.id}", class: if active { "preset-custom-pill active" } else { "preset-custom-pill" },
                                                button {
                                                    r#type: "button",
                                                    class: "preset-custom-apply",
                                                    "aria-pressed": "{active}",
                                                    onclick: move |_| {
                                                        player.update_eq(|s| {
                                                            s.apply(&key);
                                                        });
                                                        player.commit_eq();
                                                    },
                                                    "{cp.name}"
                                                }
                                                button {
                                                    r#type: "button",
                                                    class: "preset-custom-del",
                                                    "aria-label": "Excluir preset {cp.name}",
                                                    title: "Excluir preset {cp.name}",
                                                    onclick: move |_| {
                                                        player.update_eq(|s| s.delete_custom(&id));
                                                        player.commit_eq();
                                                        toasts.show(format!("Preset “{n}” excluído"), Kind::Info);
                                                    },
                                                    Icon { svg: icons::TRASH2, size: 12 }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "eq-footer",
                    button {
                        r#type: "button",
                        class: "eq-reset-btn",
                        onclick: move |_| {
                            player.update_eq(|s| {
                                s.apply("flat");
                            });
                            player.commit_eq();
                        },
                        Icon { svg: icons::ROTATE_CCW, size: 14 }
                        span { "Restaurar para Plano" }
                    }
                    button { r#type: "button", class: "eq-done-btn", onclick: move |_| close(), "Concluído" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::format_db;

    #[test]
    fn db_labels() {
        assert_eq!(format_db(3.0), "+3 dB");
        assert_eq!(format_db(-1.5), "-1.5 dB");
        assert_eq!(format_db(0.2), "0 dB");
        assert_eq!(format_db(-0.1), "0 dB");
    }
}
