use dioxus::prelude::*;
use dioxus::web::WebEventExt;
use wasm_bindgen::JsCast;

const SEEK_SELECTOR: &str = ".timeline-track-wrapper, .np-seek-track, .mini-progress-bar";

#[derive(Clone, Copy)]
pub struct TimelineDrag {
    pub drag_time: Signal<Option<f64>>,
    pub dragging: Signal<bool>,
    hover_preview: bool,
    pending: Signal<Option<f64>>,
    frame: Signal<bool>,
    rect: Signal<Option<(f64, f64)>>,
}

pub(crate) fn ratio_to_time(left: f64, width: f64, x: f64, duration: f64) -> Option<f64> {
    if !width.is_finite()
        || width <= 0.0
        || !duration.is_finite()
        || duration <= 0.0
        || !x.is_finite()
    {
        return None;
    }
    let ratio = ((x - left) / width).clamp(0.0, 1.0);
    Some(ratio * duration)
}

fn seek_element(e: &PointerEvent) -> Option<web_sys::Element> {
    let el = e
        .as_web_event()
        .target()?
        .dyn_into::<web_sys::Element>()
        .ok()?;
    el.closest(SEEK_SELECTOR).ok().flatten()
}

fn measure(e: &PointerEvent) -> Option<(f64, f64)> {
    let r = seek_element(e)?.get_bounding_client_rect();
    (r.width() > 0.0).then(|| (r.left(), r.width()))
}

fn time_from(e: &PointerEvent, rect: Option<(f64, f64)>, duration: f64) -> Option<f64> {
    let (left, width) = rect?;
    ratio_to_time(left, width, e.client_coordinates().x, duration)
}

pub fn use_timeline_drag(hover_preview: bool) -> TimelineDrag {
    TimelineDrag {
        drag_time: use_signal(|| None),
        dragging: use_signal(|| false),
        hover_preview,
        pending: use_signal(|| None),
        frame: use_signal(|| false),
        rect: use_signal(|| None),
    }
}

impl TimelineDrag {
    pub fn shown(&self, current: f64) -> f64 {
        match (*self.dragging.read(), *self.drag_time.read()) {
            (true, Some(t)) => t,
            _ => current,
        }
    }

    /// Esquece a geometria ao sair da barra. Um novo ponteiro mede uma vez.
    fn forget_rect(mut self) {
        self.rect.set(None);
    }

    fn schedule_frame(mut self) {
        if *self.frame.peek() {
            return;
        }
        self.frame.set(true);
        let mut this = self;
        if let Some(w) = web_sys::window() {
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                this.frame.set(false);
                let next = this.pending.write().take();
                if next.is_some() {
                    this.drag_time.set(next);
                }
            });
            let _ = w.request_animation_frame(cb.unchecked_ref());
        } else {
            self.frame.set(false);
        }
    }

    pub fn down(mut self, e: &PointerEvent, duration: f64) {
        let rect = measure(e);
        self.rect.set(rect);
        let Some(t) = time_from(e, rect, duration) else {
            return;
        };
        let web = e.as_web_event();
        if let Some(el) = web
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = el.set_pointer_capture(web.pointer_id());
        }
        self.pending.set(None);
        self.dragging.set(true);
        self.drag_time.set(Some(t));
    }

    pub fn enter(mut self, e: &PointerEvent) {
        if self.hover_preview {
            let rect = measure(e);
            self.rect.set(rect);
        }
    }

    /// Guarda só o último valor por frame; `get_bounding_client_rect` roda uma
    /// vez por entrada na barra, não a cada pointermove.
    pub fn moved(mut self, e: &PointerEvent, duration: f64) {
        if !*self.dragging.peek() && !self.hover_preview {
            return;
        }
        let cached = *self.rect.peek();
        let rect = match cached {
            Some(rect) => Some(rect),
            None => {
                let rect = measure(e);
                self.rect.set(rect);
                rect
            }
        };
        if let Some(t) = time_from(e, rect, duration) {
            self.pending.set(Some(t));
            self.schedule_frame();
        }
    }

    pub fn up(mut self, e: &PointerEvent, duration: f64, mut on_seek: impl FnMut(f64)) {
        if !*self.dragging.peek() {
            return;
        }
        self.pending.set(None);
        self.dragging.set(false);
        let rect = *self.rect.peek();
        let t = time_from(e, rect, duration).or(*self.drag_time.peek());
        self.drag_time
            .set(if self.hover_preview { t } else { None });
        if let Some(t) = t {
            on_seek(t);
        }
    }

    pub fn cancel(mut self) {
        self.pending.set(None);
        self.dragging.set(false);
        self.drag_time.set(None);
    }

    pub fn leave(mut self) {
        self.forget_rect();
        self.pending.set(None);
        if !*self.dragging.peek() {
            self.drag_time.set(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_maps_and_clamps_to_duration() {
        assert_eq!(ratio_to_time(100.0, 200.0, 150.0, 300.0), Some(75.0));
        assert_eq!(ratio_to_time(100.0, 200.0, 0.0, 300.0), Some(0.0));
        assert_eq!(ratio_to_time(100.0, 200.0, 999.0, 300.0), Some(300.0));
    }

    #[test]
    fn invalid_geometry_has_no_time() {
        assert_eq!(ratio_to_time(0.0, 0.0, 10.0, 30.0), None);
        assert_eq!(ratio_to_time(0.0, 10.0, f64::NAN, 30.0), None);
        assert_eq!(ratio_to_time(0.0, 10.0, 2.0, 0.0), None);
    }
}
