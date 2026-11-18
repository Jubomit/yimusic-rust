use dioxus::prelude::*;
use dioxus::web::WebEventExt;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy)]
pub struct TimelineDrag {
    pub drag_time: Signal<Option<f64>>,
    pub dragging: Signal<bool>,
    hover_preview: bool,
}

fn time_from(e: &PointerEvent, duration: f64) -> Option<f64> {
    let el = e
        .as_web_event()
        .target()?
        .dyn_into::<web_sys::Element>()
        .ok()?
        .closest(".timeline-track-wrapper, .np-seek-track, .mini-progress-bar")
        .ok()??;
    let r = el.get_bounding_client_rect();
    if r.width() <= 0.0 || duration <= 0.0 {
        return None;
    }
    let ratio = ((e.client_coordinates().x - r.left()) / r.width()).clamp(0.0, 1.0);
    Some(ratio * duration)
}

pub fn use_timeline_drag(hover_preview: bool) -> TimelineDrag {
    TimelineDrag {
        drag_time: use_signal(|| None),
        dragging: use_signal(|| false),
        hover_preview,
    }
}

impl TimelineDrag {
    pub fn shown(&self, current: f64) -> f64 {
        match (*self.dragging.read(), *self.drag_time.read()) {
            (true, Some(t)) => t,
            _ => current,
        }
    }

    pub fn down(mut self, e: &PointerEvent, duration: f64) {
        let Some(t) = time_from(e, duration) else {
            return;
        };
        let web = e.as_web_event();
        if let Some(el) = web
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = el.set_pointer_capture(web.pointer_id());
        }
        self.dragging.set(true);
        self.drag_time.set(Some(t));
    }

    pub fn moved(mut self, e: &PointerEvent, duration: f64) {
        if !*self.dragging.peek() && !self.hover_preview {
            return;
        }
        if let Some(t) = time_from(e, duration) {
            self.drag_time.set(Some(t));
        }
    }

    pub fn up(mut self, e: &PointerEvent, duration: f64, mut on_seek: impl FnMut(f64)) {
        if !*self.dragging.peek() {
            return;
        }
        self.dragging.set(false);
        let t = time_from(e, duration).or(*self.drag_time.peek());
        self.drag_time
            .set(if self.hover_preview { t } else { None });
        if let Some(t) = t {
            on_seek(t);
        }
    }

    pub fn cancel(mut self) {
        self.dragging.set(false);
        self.drag_time.set(None);
    }

    pub fn leave(mut self) {
        if !*self.dragging.peek() {
            self.drag_time.set(None);
        }
    }
}
