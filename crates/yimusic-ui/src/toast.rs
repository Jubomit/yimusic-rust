use std::cell::RefCell;
use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use wasm_bindgen::JsCast;

use crate::dom::sleep_ms;
use crate::icons::{self, Icon};

/// O toast segue "em uso" se o outro canal (mouse ou teclado) ainda está nele.
fn engaged(e: &web_sys::Event, selector: &str) -> bool {
    e.current_target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|el| el.matches(selector).unwrap_or(false))
}

const DURATION: i32 = 3000;
const MAX_TOASTS: usize = 4;

/// Erros e toasts com ação ("Desfazer") só fecham pelo botão: o usuário
/// precisa de tempo para reagir.
fn autoclose_ms(kind: Kind, has_action: bool) -> Option<i32> {
    if has_action || kind == Kind::Error {
        None
    } else {
        Some(DURATION)
    }
}

type Action = Rc<RefCell<dyn FnMut()>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Success,
    Error,
    Info,
}

#[derive(Clone)]
struct Item {
    id: u32,
    message: String,
    kind: Kind,
    action: Option<(String, Action)>,
    armed: u32,
}

impl Item {
    fn pinned(&self) -> bool {
        autoclose_ms(self.kind, self.action.is_some()).is_none()
    }
}

/// Abre espaço sem expulsar toasts fixos; se todos forem fixos, mantém todos.
fn make_room(list: &mut Vec<Item>, cap: usize) {
    while list.len() >= cap {
        let Some(at) = list.iter().position(|t| !t.pinned()) else {
            break;
        };
        list.remove(at);
    }
}

#[derive(Clone, Copy)]
pub struct Toasts {
    list: Signal<Vec<Item>>,
    next_id: Signal<u32>,
}

impl Toasts {
    pub fn new() -> Self {
        Self {
            list: Signal::new(Vec::new()),
            next_id: Signal::new(0),
        }
    }

    pub fn show(&self, message: impl Into<String>, kind: Kind) {
        self.push(message.into(), kind, None);
    }

    pub fn show_action(
        &self,
        message: impl Into<String>,
        kind: Kind,
        label: impl Into<String>,
        action: impl FnMut() + 'static,
    ) {
        let action: Action = Rc::new(RefCell::new(action));
        self.push(message.into(), kind, Some((label.into(), action)));
    }

    fn push(&self, message: String, kind: Kind, action: Option<(String, Action)>) {
        if message.is_empty() {
            return;
        }
        let mut this = *self;
        let id = *this.next_id.peek() + 1;
        this.next_id.set(id);
        {
            let mut list = this.list.write();
            make_room(&mut list, MAX_TOASTS);
            list.push(Item {
                id,
                message,
                kind,
                action,
                armed: 0,
            });
        }
        if let Some(ms) = self.delay(id) {
            this.arm(id, ms);
        }
    }

    /// Tempo restante até fechar; `None` quando o toast deve ficar aberto.
    fn delay(&self, id: u32) -> Option<i32> {
        let list = self.list.peek();
        let item = list.iter().find(|t| t.id == id)?;
        autoclose_ms(item.kind, item.action.is_some())
    }

    /// Invalida o timer pendente: pausa enquanto o mouse ou o foco estão nele.
    fn pause(&self, id: u32) {
        self.bump(id);
    }

    fn bump(&self, id: u32) -> Option<u32> {
        let mut list = *self;
        let mut list = list.list.write();
        let item = list.iter_mut().find(|t| t.id == id)?;
        item.armed += 1;
        Some(item.armed)
    }

    fn arm(&self, id: u32, ms: i32) {
        let Some(mark) = self.bump(id) else { return };
        let this = *self;
        spawn_forever(async move {
            sleep_ms(ms).await;
            let current = this
                .list
                .peek()
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.armed);
            if current == Some(mark) {
                this.dismiss(id);
            }
        });
    }

    fn dismiss(&self, id: u32) {
        let mut this = *self;
        this.list.write().retain(|t| t.id != id);
    }
}

#[component]
pub fn ToastHost() -> Element {
    let toasts = use_context::<Toasts>();
    let list = toasts.list.read().clone();
    // Telas-6: a região `status` fica montada o tempo todo (ARIA22: o papel
    // tem de existir antes da mensagem) e recebe só o texto do último toast
    // que não é erro. Erro continua em `role="alert"` próprio, fora dela,
    // para não ser anunciado duas vezes.
    let latest_status = list
        .iter()
        .rev()
        .find(|t| t.kind != Kind::Error)
        // Mensagem repetida ("Removida da fila" duas vezes) não muda o texto
        // e não seria anunciada: o id alterna um espaço não separável no fim.
        .map(|t| {
            if t.id % 2 == 1 {
                format!("{}\u{a0}", t.message)
            } else {
                t.message.clone()
            }
        })
        .unwrap_or_default();
    rsx! {
        div { class: "sr-only", role: "status", "aria-live": "polite", "{latest_status}" }
        div { class: "app-toast-host",
            for t in list {
                {
                    let id = t.id;
                    let (class, svg) = match t.kind {
                        Kind::Success => ("app-toast app-toast-success", icons::CHECK_CIRCLE2),
                        Kind::Error => ("app-toast app-toast-error", icons::ALERT_CIRCLE),
                        Kind::Info => ("app-toast app-toast-info", icons::INFO),
                    };
                    rsx! {
                        div {
                            key: "{id}",
                            class,
                            role: if t.kind == Kind::Error { "alert" },
                            onmouseenter: move |_| toasts.pause(id),
                            onmouseleave: move |e| {
                                use dioxus::web::WebEventExt;
                                if engaged(&e.as_web_event(), ":focus-within") {
                                    return;
                                }
                                if let Some(ms) = toasts.delay(id) {
                                    toasts.arm(id, ms);
                                }
                            },
                            onfocusin: move |_| toasts.pause(id),
                            onfocusout: move |e| {
                                use dioxus::web::WebEventExt;
                                if engaged(&e.as_web_event(), ":hover") {
                                    return;
                                }
                                if let Some(ms) = toasts.delay(id) {
                                    toasts.arm(id, ms);
                                }
                            },
                            Icon { svg, size: 16 }
                            span { "{t.message}" }
                            if let Some((label, action)) = t.action.clone() {
                                button {
                                    class: "app-toast-action",
                                    onclick: move |_| {
                                        (action.borrow_mut())();
                                        toasts.dismiss(id);
                                    },
                                    "{label}"
                                }
                            }
                            button { class: "app-toast-close", "aria-label": "Fechar", onclick: move |_| toasts.dismiss(id),
                                Icon { svg: icons::X, size: 14 }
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
    fn errors_and_actions_never_autoclose() {
        assert_eq!(autoclose_ms(Kind::Error, false), None);
        assert_eq!(autoclose_ms(Kind::Error, true), None);
        assert_eq!(autoclose_ms(Kind::Success, true), None);
        assert_eq!(autoclose_ms(Kind::Info, true), None);
        assert_eq!(autoclose_ms(Kind::Success, false), Some(DURATION));
        assert_eq!(autoclose_ms(Kind::Info, false), Some(DURATION));
    }

    fn item(id: u32, kind: Kind, action: Option<(String, Action)>) -> Item {
        Item {
            id,
            message: "x".into(),
            kind,
            action,
            armed: 0,
        }
    }

    #[test]
    fn pinned_toasts_are_not_evicted() {
        let undo: Action = Rc::new(RefCell::new(|| {}));
        let mut list: Vec<Item> = (0..MAX_TOASTS)
            .map(|i| {
                item(
                    i as u32,
                    Kind::Info,
                    Some(("Desfazer".into(), undo.clone())),
                )
            })
            .collect();
        make_room(&mut list, MAX_TOASTS);
        assert_eq!(list.len(), MAX_TOASTS, "todos fixos: nenhum é removido");
        list.push(item(99, Kind::Info, None));
        make_room(&mut list, MAX_TOASTS);
        assert_eq!(list.len(), MAX_TOASTS);
        assert!(
            list.iter().all(|t| t.pinned()),
            "o novo toast simples sai antes de um Desfazer"
        );
    }
}
