use dioxus::prelude::*;
use serde_json::json;

use crate::icons::{self, Icon};
use crate::session::Session;
use crate::toast::{Kind, Toasts};

fn label_for(min: u32) -> String {
    match min {
        0 => "Desligado".into(),
        60 => "1 hora".into(),
        m => format!("{m} min"),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Idle,
    Set,
    Change,
    Remove,
    AutoLockOff,
}

#[component]
pub fn SecurityPanel() -> Element {
    let session = use_context::<Session>();
    let toasts = use_context::<Toasts>();
    let mut pin = use_signal(String::new);
    let mut pin2 = use_signal(String::new);
    let mut current = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut mode = use_signal(|| Mode::Idle);
    let mut pending = use_signal(|| 0u32);
    let sec = session.lock.read().clone();
    let mut reset = move || {
        pin.set(String::new());
        pin2.set(String::new());
        current.set(String::new());
        error.set(String::new());
        mode.set(Mode::Idle);
    };

    let submit = move |e: FormEvent| {
        e.prevent_default();
        let m = *mode.peek();
        if m != Mode::Remove && m != Mode::AutoLockOff && *pin.peek() != *pin2.peek() {
            error.set("Os PINs não coincidem.".into());
            return;
        }
        let (cur, new_pin, minutes) = (current.peek().clone(), pin.peek().clone(), *pending.peek());
        let has_pin = session.lock.peek().has_pin;
        spawn(async move {
            let res = match m {
                Mode::Remove => session.security("security_remove_pin", json!({ "currentPin": cur })).await,
                Mode::AutoLockOff => session.security("security_set_auto_lock", json!({ "minutes": minutes, "currentPin": cur })).await,
                _ => session.security("security_set_pin", json!({ "pin": new_pin, "currentPin": if has_pin { Some(cur) } else { None } })).await,
            };
            if !res.success {
                error.set(
                    res.error
                        .unwrap_or_else(|| "Não foi possível salvar o PIN.".into()),
                );
                return;
            }
            toasts.show(
                match m {
                    Mode::Remove => "PIN removido",
                    Mode::AutoLockOff if minutes == 0 => "Bloqueio automático desligado",
                    Mode::AutoLockOff => "Bloqueio automático alterado",
                    _ => "PIN salvo",
                },
                Kind::Success,
            );
            reset();
        });
    };

    let change_auto_lock = move |e: FormEvent| {
        let Ok(minutes) = e.value().parse::<u32>() else {
            return;
        };
        let cur = session.lock.peek().auto_lock_minutes;
        if cur > 0 && (minutes == 0 || minutes > cur) {
            error.set(String::new());
            current.set(String::new());
            pending.set(minutes);
            mode.set(Mode::AutoLockOff);
            return;
        }
        spawn(async move {
            let res = session
                .security("security_set_auto_lock", json!({ "minutes": minutes }))
                .await;
            if !res.success {
                toasts.show(
                    res.error
                        .unwrap_or_else(|| "Não foi possível alterar".into()),
                    Kind::Error,
                );
            }
        });
    };

    let m = mode();
    rsx! {
        div { class: "sp-panel",
            label { class: "sp-row",
                span { "Bloqueio automático" }
                select { value: "{sec.auto_lock_minutes}", disabled: !sec.has_pin, "aria-label": "Bloqueio automático", onchange: change_auto_lock,
                    for opt in sec.auto_lock_options.iter().copied() {
                        option { key: "{opt}", value: "{opt}", selected: opt == sec.auto_lock_minutes, "{label_for(opt)}" }
                    }
                }
            }
            if !sec.has_pin {
                p { class: "sp-hint", "Defina um PIN para ativar o bloqueio por inatividade, tela bloqueada ou suspensão." }
            }
            if m == Mode::Idle {
                div { class: "sp-actions",
                    if sec.has_pin {
                        button {
                            r#type: "button",
                            class: "btn btn--secondary am-btn",
                            onclick: move |_| {
                                spawn(async move {
                                    session.security("security_lock", json!({})).await;
                                });
                            },
                            Icon { svg: icons::LOCK, size: 14 }
                            span { "Bloquear agora" }
                        }
                        button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| mode.set(Mode::Change),
                            Icon { svg: icons::KEY_ROUND, size: 14 }
                            span { "Alterar PIN" }
                        }
                        button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| mode.set(Mode::Remove), span { "Remover PIN" } }
                    } else {
                        button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| mode.set(Mode::Set),
                            Icon { svg: icons::KEY_ROUND, size: 14 }
                            span { "Definir PIN" }
                        }
                    }
                }
            } else {
                form { class: "sp-form", "data-no-media-keys": "true", onsubmit: submit,
                    if sec.has_pin {
                        input {
                            r#type: "password",
                            placeholder: "PIN atual",
                            value: "{current}",
                            oninput: move |e| current.set(e.value()),
                            autocomplete: "off",
                            maxlength: "{sec.pin_max}",
                            "aria-label": "PIN atual",
                        }
                    }
                    if m == Mode::AutoLockOff {
                        p { class: "sp-hint",
                            if pending() == 0 { "Digite o PIN para desligar o bloqueio automático." } else { "Digite o PIN para aumentar o tempo do bloqueio automático." }
                        }
                    }
                    if m != Mode::Remove && m != Mode::AutoLockOff {
                        input {
                            r#type: "password",
                            placeholder: "Novo PIN ({sec.pin_min}–{sec.pin_max} caracteres)",
                            value: "{pin}",
                            oninput: move |e| pin.set(e.value()),
                            autocomplete: "off",
                            maxlength: "{sec.pin_max}",
                            "aria-label": "Novo PIN",
                        }
                        input {
                            r#type: "password",
                            placeholder: "Repita o novo PIN",
                            value: "{pin2}",
                            oninput: move |e| pin2.set(e.value()),
                            autocomplete: "off",
                            maxlength: "{sec.pin_max}",
                            "aria-label": "Repita o novo PIN",
                        }
                    }
                    if !error().is_empty() {
                        span { class: "sp-error", role: "alert", "{error}" }
                    }
                    div { class: "sp-actions",
                        button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| reset(), "Cancelar" }
                        button { r#type: "submit", class: "btn am-btn am-btn-danger-solid",
                            match m {
                                Mode::Remove => "Remover",
                                Mode::AutoLockOff => {
                                    if pending() == 0 {
                                        "Desligar"
                                    } else {
                                        "Salvar"
                                    }
                                }
                                _ => "Salvar PIN",
                            }
                        }
                    }
                }
            }
            div { class: "sp-title sp-title-gap",
                Icon { svg: icons::EYE, size: 15 }
                strong { "Privacidade" }
            }
            label { class: "sp-check",
                input {
                    r#type: "checkbox",
                    checked: sec.lyrics_external,
                    onchange: move |e| {
                        let on = e.checked();
                        spawn(async move {
                            let res = session.security("security_set_lyrics_external", json!({ "enabled": on })).await;
                            if !res.success {
                                toasts.show(res.error.unwrap_or_else(|| "Não foi possível alterar".into()), Kind::Error);
                            }
                        });
                    },
                }
                span {
                    "Buscar letras sincronizadas no LRCLIB. Envia o "
                    u { "título e o artista" }
                    " da faixa a um serviço de terceiros."
                }
            }
            p { class: "sp-hint",
                "O YiMusic não tem telemetria nem analytics. O login principal abre seu navegador e captura a sessão localmente, num perfil temporário apagado em seguida."
            }
        }
    }
}
