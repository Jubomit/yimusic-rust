use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use wasm_bindgen::{JsCast, JsValue};

use crate::components::shared::CoverImage;
use crate::dom::sleep_ms;

const RAMP_STEPS: u32 = 20;
const RAMP_STEP_MS: i32 = 30;
const COVER_EXIT_MS: i32 = 220;

#[component]
pub fn Presence(open: bool, #[props(default = 200)] exit_ms: i32, children: Element) -> Element {
    let mut mounted = use_signal(|| open);
    let mut turn = use_signal(|| 0u32);
    use_effect(use_reactive!(|open| {
        let mark = *turn.peek() + 1;
        turn.set(mark);
        if open {
            mounted.set(true);
        } else if *mounted.peek() {
            spawn(async move {
                sleep_ms(exit_ms).await;
                if *turn.peek() == mark {
                    mounted.set(false);
                }
            });
        }
    }));
    if !open && !mounted() {
        return rsx! {};
    }
    rsx! {
        div { class: if open { "presence" } else { "presence leaving" }, inert: (!open).then_some("true"), {children} }
    }
}

pub fn use_last<T: Clone + 'static>(value: Option<T>) -> Option<T> {
    let last = use_hook(|| Rc::new(RefCell::new(None::<T>)));
    if value.is_some() {
        *last.borrow_mut() = value;
    }
    let held = last.borrow().clone();
    held
}

fn set_playback_rate(el: &web_sys::Element, rate: f64) {
    let call = || -> Result<(), JsValue> {
        let list = js_sys::Reflect::get(el, &"getAnimations".into())?
            .dyn_into::<js_sys::Function>()?
            .call0(el)?;
        let animation = js_sys::Reflect::get_u32(&list, 0)?;
        if animation.is_object() {
            js_sys::Reflect::set(&animation, &"playbackRate".into(), &rate.into())?;
        }
        Ok(())
    };
    let _ = call();
}

#[component]
pub fn Disc(spinning: bool, playing: bool) -> Element {
    let mut label = use_signal(|| None::<web_sys::Element>);
    let mut rate = use_signal(|| 0.0f64);
    let mut turn = use_signal(|| 0u32);
    use_effect(use_reactive!(|(spinning, playing)| {
        let Some(el) = label() else { return };
        let mark = *turn.peek() + 1;
        turn.set(mark);
        if !spinning {
            rate.set(0.0);
            return;
        }
        let from = *rate.peek();
        let to = if playing { 1.0 } else { 0.0 };
        set_playback_rate(&el, from);
        spawn(async move {
            for step in 1..=RAMP_STEPS {
                sleep_ms(RAMP_STEP_MS).await;
                if *turn.peek() != mark {
                    return;
                }
                let now = from + (to - from) * f64::from(step) / f64::from(RAMP_STEPS);
                rate.set(now);
                set_playback_rate(&el, now);
            }
        });
    }));
    rsx! {
        svg {
            class: if spinning { "disc turning" } else { "disc" },
            view_box: "0 0 200 200",
            "aria-hidden": "true",
            circle { class: "disc-ink", cx: "100", cy: "100", r: "99" }
            g { class: "disc-rings",
                for r in [90, 82, 74, 66, 58, 50] {
                    circle { key: "{r}", cx: "100", cy: "100", r: "{r}" }
                }
            }
            path { class: "disc-shine", d: "M100 100 158 20a99 99 0 0 1 28 32zM100 100 42 180a99 99 0 0 1-28-32z" }
            g {
                class: "disc-label",
                onmounted: move |e| {
                    use dioxus::web::WebEventExt;
                    label.set(Some(e.as_web_event()));
                },
                circle { class: "disc-tint", cx: "100", cy: "100", r: "34" }
                path { class: "disc-mark", d: "M100 74a26 26 0 0 1 23 14M100 126a26 26 0 0 1-23-14" }
            }
            circle { class: "disc-ink", cx: "100", cy: "100", r: "4" }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Layer {
    key: u32,
    id: String,
    src: String,
    leaving: bool,
}

#[component]
pub fn CoverSwap(id: String, src: String, alt: String, #[props(default)] class: String) -> Element {
    let mut layers = use_signal(|| {
        vec![Layer {
            key: 0,
            id: id.clone(),
            src: src.clone(),
            leaving: false,
        }]
    });
    use_effect(use_reactive!(|(id, src)| {
        let last = layers.peek().last().cloned();
        let key = match last {
            Some(l) if l.id == id && l.src == src => return,
            Some(l) if l.id == id => {
                if let Some(l) = layers.write().last_mut() {
                    l.src = src;
                }
                return;
            }
            Some(l) => l.key + 1,
            None => 0,
        };
        {
            let mut list = layers.write();
            for l in list.iter_mut() {
                l.leaving = true;
            }
            list.push(Layer {
                key,
                id,
                src,
                leaving: false,
            });
        }
        spawn(async move {
            sleep_ms(COVER_EXIT_MS).await;
            layers.write().retain(|l| !l.leaving);
        });
    }));
    rsx! {
        for l in layers() {
            CoverImage {
                key: "{l.key}",
                src: l.src.clone(),
                alt: if l.leaving { String::new() } else { alt.clone() },
                class: if l.leaving {
                    format!("{class} cover-out")
                } else if l.key > 0 {
                    format!("{class} cover-in")
                } else {
                    class.clone()
                },
            }
        }
    }
}
