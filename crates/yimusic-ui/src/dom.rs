use std::cell::Cell;
use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

pub fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

pub fn element_by_id(id: &str) -> Option<HtmlElement> {
    document()?.get_element_by_id(id)?.dyn_into().ok()
}

pub fn panic_screen(message: &str) {
    let Some(doc) = document() else {
        return;
    };
    if let Some(w) = web_sys::window() {
        let invoke = js_sys::Reflect::get(&w, &"__TAURI_INTERNALS__".into())
            .and_then(|t| js_sys::Reflect::get(&t, &"invoke".into()))
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
        if let Some(f) = invoke {
            let args = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&args, &"kind".into(), &"Panic".into());
            let _ = js_sys::Reflect::set(&args, &"message".into(), &message.into());
            let _ = f.call2(&JsValue::NULL, &"app_log_error".into(), &args);
        }
    }
    if doc.get_element_by_id("panic-screen").is_some() {
        return;
    }
    let Ok(root) = doc.create_element("div") else {
        return;
    };
    root.set_id("panic-screen");
    root.set_class_name("dev-error-boundary-screen");
    root.set_inner_html(
        "<div class=\"dev-error-boundary-card\" role=\"alertdialog\" aria-labelledby=\"panic-title\">\
         <h1 class=\"dev-boundary-title\" id=\"panic-title\">Falha de Renderização</h1>\
         <p class=\"dev-boundary-subtitle\">Algo deu errado ao mostrar esta tela. Recarregar o aplicativo costuma resolver.</p>\
         <div class=\"dev-boundary-actions\"><button class=\"btn btn--primary dev-boundary-btn-primary\" type=\"button\">\
         Recarregar Aplicativo</button></div></div>",
    );
    if let Some(body) = doc.body() {
        let _ = body.append_child(&root);
    }
    if let Some(btn) = doc.query_selector("#panic-screen button").ok().flatten() {
        if let Ok(b) = btn.dyn_into::<web_sys::HtmlElement>() {
            let reload = Closure::<dyn FnMut()>::new(|| {
                if let Some(w) = web_sys::window() {
                    let _ = w.location().reload();
                }
            });
            let _ = b.add_event_listener_with_callback("click", reload.as_ref().unchecked_ref());
            reload.forget();
            let _ = b.focus();
        }
    }
}

pub async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

const TEXT_INPUT_TYPES: [&str; 7] = [
    "text", "search", "password", "email", "number", "url", "tel",
];

pub fn is_text_field(el: &Element) -> bool {
    let tag = el.tag_name();
    if tag == "TEXTAREA" || tag == "SELECT" {
        return true;
    }
    if el
        .dyn_ref::<HtmlElement>()
        .is_some_and(HtmlElement::is_content_editable)
    {
        return true;
    }
    tag == "INPUT"
        && TEXT_INPUT_TYPES.contains(
            &el.get_attribute("type")
                .unwrap_or_else(|| "text".into())
                .as_str(),
        )
}

pub fn slider_or_field_focused() -> bool {
    let Some(el) = document().and_then(|d| d.active_element()) else {
        return false;
    };
    let tag = el.tag_name();
    matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT")
        || el
            .dyn_ref::<HtmlElement>()
            .is_some_and(HtmlElement::is_content_editable)
        || el.get_attribute("role").as_deref() == Some("slider")
        || el.closest("[role=\"slider\"]").ok().flatten().is_some()
}

const INTERACTIVE: &str = "button, a, input, select, summary, [role='button'], [role='link'], [role='slider'], [role='switch'], [role='checkbox'], [role='menuitem'], [role='option'], [role='tab'], [role='radio']";

pub fn interactive_owner(el: &Element) -> Option<Element> {
    el.closest(INTERACTIVE).ok().flatten()
}

thread_local! {
    static CLICKED: RefCell<Option<Element>> = const { RefCell::new(None) };
}

pub fn track_clicked_control() {
    let on_pointer = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        let owner = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| interactive_owner(&t));
        CLICKED.with(|c| *c.borrow_mut() = owner);
    });
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback_and_bool(
            "pointerdown",
            on_pointer.as_ref().unchecked_ref(),
            true,
        );
    }
    on_pointer.forget();
}

pub fn forget_clicked_control() {
    CLICKED.with(|c| *c.borrow_mut() = None);
}

pub fn was_clicked(el: &Element) -> bool {
    CLICKED.with(|c| c.borrow().as_ref() == Some(el))
}

pub fn on_window_keydown(handler: impl FnMut(KeyboardEvent) + 'static) {
    let closure = Closure::<dyn FnMut(KeyboardEvent)>::new(handler);
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
    }
    closure.forget();
}

pub fn on_window_keyup(handler: impl FnMut(KeyboardEvent) + 'static) {
    let closure = Closure::<dyn FnMut(KeyboardEvent)>::new(handler);
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback("keyup", closure.as_ref().unchecked_ref());
    }
    closure.forget();
}

const KEYBOARD_FLASH_ATTR: &str = "data-kbd-instant";
const KEYBOARD_FLASH_MS: i32 = 250;

type KeyboardFlashTimer = Closure<dyn FnMut(JsValue)>;

thread_local! {
    static KEYBOARD_FLASH: Cell<u32> = const { Cell::new(0) };
    // Reutilizado entre teclas: recriar por Espaço vazaria uma Closure por
    // toque, o dia inteiro.
    static KEYBOARD_FLASH_TIMER: RefCell<Option<KeyboardFlashTimer>> = const { RefCell::new(None) };
}

/// Trocas vindas do teclado (Espaço/Enter) não animam: o atalho é repetido o
/// dia inteiro e a transição faria o app parecer atrasado. Marca o `<html>`
/// por uma janela curta, até o próximo frame pintar o estado novo.
pub fn flash_keyboard_input() {
    let Some(root) = document().and_then(|d| d.document_element()) else {
        return;
    };
    let _ = root.set_attribute(KEYBOARD_FLASH_ATTR, "");
    let stamp = KEYBOARD_FLASH.with(|s| {
        let next = s.get().wrapping_add(1);
        s.set(next);
        next
    });
    let Some(w) = web_sys::window() else {
        return;
    };
    KEYBOARD_FLASH_TIMER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let clear = slot.get_or_insert_with(|| {
            Closure::<dyn FnMut(JsValue)>::new(|stamp: JsValue| {
                // Um flash mais novo já assumiu a janela; não apaga o dele.
                if KEYBOARD_FLASH.with(|s| s.get()) != stamp.as_f64().unwrap_or(-1.0) as u32 {
                    return;
                }
                if let Some(root) = document().and_then(|d| d.document_element()) {
                    let _ = root.remove_attribute(KEYBOARD_FLASH_ATTR);
                }
            })
        });
        let args = js_sys::Array::new();
        args.push(&JsValue::from(stamp));
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments(
            clear.as_ref().unchecked_ref(),
            KEYBOARD_FLASH_MS,
            &args,
        );
    });
}

pub struct Listener {
    target: web_sys::EventTarget,
    name: &'static str,
    capture: bool,
    closure: Closure<dyn FnMut(web_sys::Event)>,
}

impl Listener {
    pub fn on(
        target: web_sys::EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Self {
        let closure = Closure::<dyn FnMut(web_sys::Event)>::new(handler);
        let _ = target.add_event_listener_with_callback_and_bool(
            name,
            closure.as_ref().unchecked_ref(),
            capture,
        );
        Self {
            target,
            name,
            capture,
            closure,
        }
    }

    pub fn window(
        name: &'static str,
        capture: bool,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Option<Self> {
        Some(Self::on(web_sys::window()?.into(), name, capture, handler))
    }

    pub fn document(
        name: &'static str,
        capture: bool,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Option<Self> {
        Some(Self::on(document()?.into(), name, capture, handler))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.name,
            self.closure.as_ref().unchecked_ref(),
            self.capture,
        );
    }
}

pub fn event_inside(e: &web_sys::Event, selector: &str) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .and_then(|el| el.closest(selector).ok().flatten())
        .is_some()
}

pub fn press_key(e: &dioxus::prelude::KeyboardEvent) -> bool {
    use dioxus::prelude::Key;
    use dioxus::web::WebEventExt;
    if !(e.key() == Key::Enter || e.key() == Key::Character(" ".into())) {
        return false;
    }
    let web = e.as_web_event();
    let on_card = web
        .target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            el.get_attribute("role").as_deref() == Some("button") && el.tag_name() != "BUTTON"
        });
    if !on_card {
        return false;
    }
    web.prevent_default();
    web.stop_propagation();
    true
}

pub fn stop_native(e: &dioxus::prelude::Event<dioxus::prelude::MouseData>) {
    use dioxus::web::WebEventExt;
    e.as_web_event().stop_propagation();
}

pub async fn copy_text(text: &str) -> bool {
    let Some(w) = web_sys::window() else {
        return false;
    };
    let clipboard =
        js_sys::Reflect::get(&w.navigator(), &"clipboard".into()).unwrap_or(JsValue::UNDEFINED);
    let Ok(write) = js_sys::Reflect::get(&clipboard, &"writeText".into())
        .and_then(|f| f.dyn_into::<js_sys::Function>())
    else {
        return false;
    };
    let Ok(promise) = write
        .call1(&clipboard, &text.into())
        .and_then(|p| p.dyn_into::<js_sys::Promise>())
    else {
        return false;
    };
    wasm_bindgen_futures::JsFuture::from(promise).await.is_ok()
}

pub fn reduced_motion() -> bool {
    web_sys::window()
        .and_then(|w| {
            w.match_media("(prefers-reduced-motion: reduce)")
                .ok()
                .flatten()
        })
        .is_some_and(|m| m.matches())
}

pub fn scroll_behavior(reduce: bool) -> web_sys::ScrollBehavior {
    if reduce {
        web_sys::ScrollBehavior::Auto
    } else {
        web_sys::ScrollBehavior::Smooth
    }
}

pub fn scroll_into_view_smooth(el: &Element) {
    let opts = web_sys::ScrollIntoViewOptions::new();
    opts.set_behavior(scroll_behavior(reduced_motion()));
    opts.set_block(web_sys::ScrollLogicalPosition::Start);
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

const FOCUSABLE: &str = "a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

thread_local! {
    static MODALS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: RefCell<u32> = const { RefCell::new(0) };
}

pub struct ModalA11y {
    id: u32,
    listener: Closure<dyn FnMut(KeyboardEvent)>,
    previous: Option<HtmlElement>,
}

impl ModalA11y {
    pub fn open(dialog_id: &'static str, mut on_close: impl FnMut() + 'static) -> Self {
        let id = NEXT_ID.with(|n| {
            let mut n = n.borrow_mut();
            *n += 1;
            *n
        });
        MODALS.with(|m| m.borrow_mut().push(id));
        let previous = document()
            .and_then(|d| d.active_element())
            .and_then(|e| e.dyn_into::<HtmlElement>().ok());

        if let Some(node) = element_by_id(dialog_id) {
            let first = node
                .query_selector("[data-autofocus]")
                .ok()
                .flatten()
                .or_else(|| node.query_selector(FOCUSABLE).ok().flatten())
                .and_then(|e| e.dyn_into::<HtmlElement>().ok());
            match first {
                Some(el) => {
                    let _ = el.focus();
                }
                None => {
                    let _ = node.set_attribute("tabindex", "-1");
                    let _ = node.focus();
                }
            }
        }

        let listener = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            let top = MODALS.with(|m| m.borrow().last().copied());
            if top != Some(id) {
                return;
            }
            let Some(node) = element_by_id(dialog_id) else {
                return;
            };
            if node.closest("[inert]").ok().flatten().is_some() {
                return;
            }
            if e.key() == "Escape" {
                e.stop_propagation();
                on_close();
                return;
            }
            if e.key() != "Tab" {
                return;
            }
            let items: Vec<HtmlElement> = node
                .query_selector_all(FOCUSABLE)
                .map(|list| {
                    (0..list.length())
                        .filter_map(|i| list.item(i))
                        .filter_map(|n| n.dyn_into::<HtmlElement>().ok())
                        .filter(|el| el.offset_parent().is_some())
                        .collect()
                })
                .unwrap_or_default();
            let (Some(first), Some(last)) = (items.first(), items.last()) else {
                e.prevent_default();
                return;
            };
            let active = document().and_then(|d| d.active_element());
            let inside = active
                .as_ref()
                .is_some_and(|a| node.contains(Some(a.unchecked_ref())));
            let is = |el: &HtmlElement| {
                active
                    .as_ref()
                    .is_some_and(|a| a == el.unchecked_ref::<Element>())
            };
            if e.shift_key() && (is(first) || !inside) {
                e.prevent_default();
                let _ = last.focus();
            } else if !e.shift_key() && (is(last) || !inside) {
                e.prevent_default();
                let _ = first.focus();
            }
        });
        if let Some(d) = document() {
            let _ = d.add_event_listener_with_callback_and_bool(
                "keydown",
                listener.as_ref().unchecked_ref(),
                true,
            );
        }
        Self {
            id,
            listener,
            previous,
        }
    }
}

impl Drop for ModalA11y {
    fn drop(&mut self) {
        if let Some(d) = document() {
            let _ = d.remove_event_listener_with_callback_and_bool(
                "keydown",
                self.listener.as_ref().unchecked_ref(),
                true,
            );
        }
        MODALS.with(|m| m.borrow_mut().retain(|x| *x != self.id));
        if let Some(prev) = &self.previous {
            let _ = prev.focus();
        }
    }
}

pub fn scroll_center(container_id: &str, selector: &str) {
    let Some(c) = element_by_id(container_id) else {
        return;
    };
    let Ok(Some(el)) = c.query_selector(selector) else {
        return;
    };
    let Ok(el) = el.dyn_into::<HtmlElement>() else {
        return;
    };
    let top = (el.offset_top() - c.offset_height() / 2 + el.offset_height() / 2).max(0);
    let opts = web_sys::ScrollToOptions::new();
    opts.set_top(f64::from(top));
    opts.set_behavior(scroll_behavior(reduced_motion()));
    c.scroll_to_with_scroll_to_options(&opts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_scrolls_without_animation() {
        assert_eq!(scroll_behavior(true), web_sys::ScrollBehavior::Auto);
        assert_eq!(scroll_behavior(false), web_sys::ScrollBehavior::Smooth);
    }
}
