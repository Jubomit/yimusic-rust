use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

use crate::dom::{self, ModalA11y};
use crate::icons::{self, Icon};
use crate::state::Player;

const DIALOG_ID: &str = "visualizer-dialog";
const CANVAS_ID: &str = "visualizer-canvas";

/// Cores do espectro quando a faixa não traz paleta própria.
const DEFAULT_PRIMARY: &str = "#ff0055";
const DEFAULT_SECONDARY: &str = "#ffaa00";

fn draw(data: &[u8], color: &str, secondary: &str) {
    let Some(canvas) = dom::document()
        .and_then(|d| d.get_element_by_id(CANVAS_ID))
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    let rect = canvas.get_bounding_client_rect();
    let (width, height) = (rect.width(), rect.height());
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
    let (w, h) = ((width * dpr).round() as u32, (height * dpr).round() as u32);
    if canvas.width() != w || canvas.height() != h {
        canvas.set_width(w);
        canvas.set_height(h);
    }
    let Some(ctx) = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
    else {
        return;
    };
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, width, height);
    let bars = 32.0;
    let bar_w = width / bars * 0.7;
    let spacing = width / bars * 0.3;
    let round_rect = js_sys::Reflect::get(&ctx, &"roundRect".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    for i in 0..32 {
        let v = f64::from(data.get(i).copied().unwrap_or(0));
        let bar_h = (v / 255.0 * (height - 60.0)).max(6.0);
        let x = i as f64 * (bar_w + spacing) + spacing / 2.0;
        let y = height - bar_h - 20.0;
        let g = ctx.create_linear_gradient(0.0, y, 0.0, height);
        let _ = g.add_color_stop(0.0, color);
        let _ = g.add_color_stop(1.0, secondary);
        ctx.set_fill_style_canvas_gradient(&g);
        ctx.begin_path();
        match &round_rect {
            Some(f) => {
                let radii = js_sys::Array::of4(&4.into(), &4.into(), &0.into(), &0.into());
                let args =
                    js_sys::Array::of5(&x.into(), &y.into(), &bar_w.into(), &bar_h.into(), &radii);
                let _ = f.apply(&ctx, &args);
            }
            None => ctx.rect(x, y, bar_w, bar_h),
        }
        ctx.fill();
        ctx.set_fill_style_str("#ffffff");
        ctx.begin_path();
        let _ = ctx.arc(x + bar_w / 2.0, y - 4.0, 2.5, 0.0, std::f64::consts::TAU);
        ctx.fill();
    }
}

fn fullscreen_element() -> bool {
    dom::document()
        .and_then(|d| d.fullscreen_element())
        .is_some()
}

#[component]
pub fn VisualizerOverlay() -> Element {
    let mut player = use_context::<Player>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut full = use_signal(fullscreen_element);
    // Sair da tela cheia por Esc/F11 não passa por `toggle_full`; sem ouvir
    // `fullscreenchange` o ícone ficava preso em "sair da tela cheia".
    let fs_listener = use_hook(|| {
        Rc::new(RefCell::new(dom::Listener::document(
            "fullscreenchange",
            false,
            move |_| full.set(fullscreen_element()),
        )))
    });
    use_drop(move || {
        fs_listener.borrow_mut().take();
    });
    use_effect(move || crate::engine::cmd("visualizer", serde_json::json!(true)));
    use_drop(move || crate::engine::cmd("visualizer", serde_json::json!(false)));
    let track = player.current.read().clone();

    use_effect(move || {
        let data = player.spectrum.read().clone();
        let t = player.current.read();
        let c = if t.color.is_empty() {
            DEFAULT_PRIMARY
        } else {
            t.color.as_str()
        };
        let s = if t.secondary_color.is_empty() {
            DEFAULT_SECONDARY
        } else {
            t.secondary_color.as_str()
        };
        draw(&data, c, s);
    });

    let toggle_full = move |_| {
        let Some(doc) = dom::document() else { return };
        if fullscreen_element() {
            doc.exit_fullscreen();
            full.set(false);
            return;
        }
        if let Some(el) = doc.get_element_by_id("visualizer-overlay") {
            let res: Result<(), JsValue> = el.request_fullscreen();
            full.set(res.is_ok());
        }
    };

    rsx! {
        div {
            id: "visualizer-overlay",
            class: "modal-backdrop visualizer-overlay-modal",
            onclick: move |_| player.show_visualizer.set(false),
            div {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Visualizador de espectro",
                class: "modal-card visualizer-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| {
                    a11y.set(Some(ModalA11y::open(DIALOG_ID, move || {
                        if fullscreen_element() {
                            return;
                        }
                        player.show_visualizer.set(false);
                    })));
                    let data = player.spectrum.peek().clone();
                    let t = player.current.peek().clone();
                    draw(&data, if t.color.is_empty() { DEFAULT_PRIMARY } else { &t.color }, if t.secondary_color.is_empty() { DEFAULT_SECONDARY } else { &t.secondary_color });
                },
                div { class: "visualizer-header",
                    div { class: "visualizer-title",
                        Icon { svg: icons::ACTIVITY, size: 18 }
                        span { "Espectro de Frequência em Tempo Real" }
                    }
                    div { class: "visualizer-header-actions",
                        button {
                            class: "icon-btn icon-btn--close",
                            "aria-label": if full() { "Sair da tela cheia" } else { "Visualizador em tela cheia" },
                            title: if full() { "Sair da tela cheia (Esc)" } else { "Tela cheia" },
                            onclick: toggle_full,
                            Icon { svg: if full() { icons::MINIMIZE2 } else { icons::MAXIMIZE2 }, size: 18 }
                        }
                        button { class: "icon-btn icon-btn--close", "aria-label": "Fechar visualizador", title: "Fechar", onclick: move |_| player.show_visualizer.set(false),
                            Icon { svg: icons::X, size: 18 }
                        }
                    }
                }
                div { class: "visualizer-canvas-wrap",
                    if !track.cover.is_empty() {
                        img { class: "visualizer-bg-cover", src: "{track.cover}", alt: "", "aria-hidden": "true" }
                    }
                    canvas { id: CANVAS_ID, class: "visualizer-canvas" }
                }
                div { class: "visualizer-footer",
                    div { class: "track-pill",
                        span { class: "pill-dot" }
                        span { "{track.title} — {track.artist}" }
                    }
                    span { class: "visualizer-hint", "Processamento FFT Web Audio a 30 FPS" }
                }
            }
        }
    }
}
