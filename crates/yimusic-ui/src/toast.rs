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
/// Aviso com ação precisa de tempo para reagir, mas fecha sozinho: empilhado
/// sem prazo, ele entope a tela e esconde o próximo aviso.
const UNDO_DURATION: i32 = 15000;
/// "Continuar de onde parou" é sugestão, não decisão sobre dados: fica menos.
pub const RESUME_DURATION: i32 = 8000;
const MAX_TOASTS: usize = 2;
const EXIT_MS: i32 = 200;

/// Só o erro fica aberto até o usuário fechar; todo o resto tem prazo.
fn autoclose_ms(kind: Kind, ttl: i32) -> Option<i32> {
    if kind == Kind::Error {
        None
    } else {
        Some(ttl)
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
    ttl: Option<i32>,
    armed: u32,
    leaving: bool,
}

/// Teto para o que fecha sozinho. Erro nunca é despejado: um aviso de falha
/// (sessão expirada, erro de mídia) que some sem ser lido engana o usuário, e
/// ele fica na tela até ser fechado.
fn make_room(list: &[Item], cap: usize) -> Vec<u32> {
    let open: Vec<u32> = list
        .iter()
        .filter(|t| t.kind != Kind::Error && !t.leaving)
        .map(|t| t.id)
        .collect();
    let extra = (open.len() + 1).saturating_sub(cap);
    open.into_iter().take(extra).collect()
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
        self.push(message.into(), kind, None, DURATION);
    }

    pub fn show_action(
        &self,
        message: impl Into<String>,
        kind: Kind,
        label: impl Into<String>,
        action: impl FnMut() + 'static,
    ) {
        self.show_action_for(UNDO_DURATION, message, kind, label, action);
    }

    /// Igual a `show_action`, com prazo próprio e devolvendo o id para quem
    /// precisa substituir este aviso em vez de empilhar outro.
    pub fn show_action_for(
        &self,
        ttl_ms: i32,
        message: impl Into<String>,
        kind: Kind,
        label: impl Into<String>,
        action: impl FnMut() + 'static,
    ) -> u32 {
        let action: Action = Rc::new(RefCell::new(action));
        self.push(message.into(), kind, Some((label.into(), action)), ttl_ms)
    }

    fn push(&self, message: String, kind: Kind, action: Option<(String, Action)>, ttl: i32) -> u32 {
        if message.is_empty() {
            return 0;
        }
        let mut this = *self;
        let id = *this.next_id.peek() + 1;
        this.next_id.set(id);
        let evicted = make_room(&this.list.peek(), MAX_TOASTS);
        for old in evicted {
            this.dismiss(old);
        }
        this.list.write().push(Item {
            id,
            message,
            kind,
            action,
            ttl: autoclose_ms(kind, ttl),
            armed: 0,
            leaving: false,
        });
        if let Some(ms) = self.delay(id) {
            this.arm(id, ms);
        }
        id
    }

    /// Tempo restante até fechar; `None` quando o toast deve ficar aberto.
    fn delay(&self, id: u32) -> Option<i32> {
        let list = self.list.peek();
        list.iter().find(|t| t.id == id)?.ttl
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

    pub fn dismiss(&self, id: u32) {
        let mut this = *self;
        match this.list.write().iter_mut().find(|t| t.id == id) {
            Some(t) if !t.leaving => t.leaving = true,
            _ => return,
        }
        spawn_forever(async move {
            sleep_ms(EXIT_MS).await;
            this.list.write().retain(|t| t.id != id);
        });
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
        .find(|t| t.kind != Kind::Error && !t.leaving)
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
                ToastCard {
                    key: "{t.id}",
                    id: t.id,
                    message: t.message.clone(),
                    kind: t.kind,
                    action: t.action.as_ref().map(|(label, _)| label.clone()),
                    leaving: t.leaving,
                }
            }
        }
    }
}

#[component]
fn ToastCard(
    id: u32,
    message: String,
    kind: Kind,
    action: Option<String>,
    leaving: bool,
) -> Element {
    let toasts = use_context::<Toasts>();
    let (class, svg) = match kind {
        Kind::Success => ("app-toast app-toast-success", icons::CHECK_CIRCLE2),
        Kind::Error => ("app-toast app-toast-error", icons::ALERT_CIRCLE),
        Kind::Info => ("app-toast app-toast-info", icons::INFO),
    };
    rsx! {
        div {
            class: if leaving { "{class} leaving" } else { "{class}" },
            inert: leaving.then_some("true"),
            role: if kind == Kind::Error { "alert" },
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
            span { "{message}" }
            if let Some(label) = action {
                button {
                    class: "app-toast-action",
                    onclick: move |_| {
                        let run = toasts
                            .list
                            .peek()
                            .iter()
                            .find(|t| t.id == id)
                            .and_then(|t| t.action.clone());
                        if let Some((_, action)) = run {
                            (action.borrow_mut())();
                        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_errors_never_autoclose() {
        assert_eq!(autoclose_ms(Kind::Error, DURATION), None);
        assert_eq!(autoclose_ms(Kind::Error, UNDO_DURATION), None);
        assert_eq!(
            autoclose_ms(Kind::Info, RESUME_DURATION),
            Some(RESUME_DURATION)
        );
        assert_eq!(
            autoclose_ms(Kind::Success, UNDO_DURATION),
            Some(UNDO_DURATION)
        );
        assert_eq!(autoclose_ms(Kind::Info, DURATION), Some(DURATION));
        const {
            assert!(
                RESUME_DURATION < UNDO_DURATION,
                "sugestão de continuar sai antes do Desfazer"
            )
        };
    }

    fn item(id: u32, kind: Kind, action: Option<(String, Action)>) -> Item {
        let ttl = autoclose_ms(
            kind,
            if action.is_some() {
                UNDO_DURATION
            } else {
                DURATION
            },
        );
        Item {
            id,
            message: "x".into(),
            kind,
            action,
            ttl,
            armed: 0,
            leaving: false,
        }
    }

    fn evict(list: &mut Vec<Item>) {
        let out = make_room(list, MAX_TOASTS);
        list.retain(|t| !out.contains(&t.id));
    }

    fn undo() -> Option<(String, Action)> {
        let undo: Action = Rc::new(RefCell::new(|| {}));
        Some(("Desfazer".into(), undo))
    }

    #[test]
    fn cap_counts_only_toasts_that_close() {
        let mut list: Vec<Item> = (0..MAX_TOASTS)
            .map(|i| item(i as u32, Kind::Info, undo()))
            .collect();
        evict(&mut list);
        assert_eq!(
            list.len(),
            MAX_TOASTS - 1,
            "abre espaço despejando o mais antigo"
        );
        list.push(item(99, Kind::Info, None));
        assert!(list.iter().all(|t| t.id != 0), "o mais antigo saiu");
        assert!(list.iter().any(|t| t.id == 99), "o novo entrou");
    }

    #[test]
    fn errors_are_never_evicted() {
        let mut list = vec![
            item(0, Kind::Error, None),
            item(1, Kind::Error, None),
            item(2, Kind::Info, None),
            item(3, Kind::Info, undo()),
        ];
        evict(&mut list);
        assert_eq!(list.len(), MAX_TOASTS + 1, "erro fica, mesmo acima do teto");
        assert_eq!(list.iter().filter(|t| t.kind == Kind::Error).count(), 2);
        assert!(list.iter().all(|t| t.id != 2), "sai o aviso mais antigo");
        assert!(
            list.iter().any(|t| t.id == 3),
            "o Desfazer continua na tela"
        );
    }
}
