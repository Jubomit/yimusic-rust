use std::cell::RefCell;
use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use crate::dom::sleep_ms;
use crate::icons::{self, Icon};

const DURATION: i32 = 3000;
const DURATION_WITH_ACTION: i32 = 6000;
const MAX_TOASTS: usize = 4;

type Action = Rc<RefCell<dyn FnMut()>>;

#[derive(Clone, Copy, PartialEq, Eq)]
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
        let ms = if action.is_some() {
            DURATION_WITH_ACTION
        } else {
            DURATION
        };
        {
            let mut list = this.list.write();
            let excess = (list.len() + 1).saturating_sub(MAX_TOASTS);
            list.drain(..excess);
            list.push(Item {
                id,
                message,
                kind,
                action,
                armed: 0,
            });
        }
        this.arm(id, ms);
    }

    fn duration(&self, id: u32) -> Option<i32> {
        self.list.peek().iter().find(|t| t.id == id).map(|t| {
            if t.action.is_some() {
                DURATION_WITH_ACTION
            } else {
                DURATION
            }
        })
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
    rsx! {
        div { class: "app-toast-host", role: "status", "aria-live": "polite",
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
                            onmouseenter: move |_| {
                                toasts.bump(id);
                            },
                            onmouseleave: move |_| {
                                if let Some(ms) = toasts.duration(id) {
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
