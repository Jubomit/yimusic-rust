use dioxus::prelude::*;
use serde_json::json;

use crate::bridge;
use crate::dom::sleep_ms;
use crate::icons::{self, Icon};
use crate::session::Session;

fn window_cmd(cmd: &'static str) {
    spawn(async move {
        let _ = bridge::invoke0::<()>(cmd).await;
    });
}

#[component]
fn LockWindowBar() -> Element {
    rsx! {
        div { class: "lock-window-bar",
            button { r#type: "button", class: "lock-win-btn", title: "Minimizar", "aria-label": "Minimizar", onclick: move |_| window_cmd("window_minimize"),
                Icon { svg: icons::MINUS, size: 14 }
            }
            button { r#type: "button", class: "lock-win-btn lock-win-close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| window_cmd("window_close"),
                Icon { svg: icons::X, size: 15 }
            }
        }
    }
}

/// Etapas da purga que falharam, para o usuário saber o que apagar à mão.
fn incomplete_purge_message(report: &serde_json::Value) -> String {
    let steps = [
        ("vault", "sessão salva"),
        ("appSession", "dados do app"),
        ("lockSettings", "PIN"),
        ("downloads", "downloads"),
        ("syncData", "dados de sincronização"),
        ("logs", "logs"),
        ("browserProfiles", "perfis de login"),
    ];
    let failed: Vec<&str> = steps
        .iter()
        .filter(|(k, _)| report.get(*k) == Some(&serde_json::Value::Bool(false)))
        .map(|(_, label)| *label)
        .collect();
    format!(
        "A purga não apagou tudo ({}). Feche o app e tente de novo; se persistir, apague a pasta de dados do YiMusic.",
        if failed.is_empty() { "etapa desconhecida".to_owned() } else { failed.join(", ") }
    )
}

#[component]
pub fn LockScreen() -> Element {
    let session = use_context::<Session>();
    let mut pin = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut wait_ms = use_signal(|| 0f64);
    let mut busy = use_signal(|| false);
    let mut confirm_purge = use_signal(|| false);
    let unreadable = session.lock.read().unreadable;

    use_effect(move || {
        if wait_ms() > 0.0 {
            spawn(async move {
                sleep_ms(500).await;
                let left = (*wait_ms.peek() - 500.0).max(0.0);
                wait_ms.set(left);
            });
        }
    });
    use_effect(move || {
        if !busy() && wait_ms() <= 0.0 {
            if let Some(el) = crate::dom::element_by_id("lock-pin") {
                let _ = el.focus();
            }
        }
    });

    // SEC-14: disponível também no bloqueio normal, sem PIN, com confirmação.
    let purge = move |_| {
        busy.set(true);
        spawn(async move {
            match bridge::invoke0::<serde_json::Value>("auth_panic_purge").await {
                // Purga incompleta não recarrega: avisa o que sobrou.
                Ok(report) if report.get("success") == Some(&serde_json::Value::Bool(false)) => {
                    busy.set(false);
                    error.set(incomplete_purge_message(&report));
                }
                Ok(_) => {
                    if let Some(w) = web_sys::window() {
                        let _ = w.location().reload();
                    }
                }
                Err(e) => {
                    busy.set(false);
                    error.set(if e.message.is_empty() {
                        "A purga não terminou. Feche o app e tente de novo.".into()
                    } else {
                        e.message
                    });
                }
            }
        });
    };

    if unreadable {
        let retry = move |_| {
            busy.set(true);
            spawn(async move {
                let r = session.security("security_retry_load", json!({})).await;
                busy.set(false);
                if !r.success {
                    error.set(
                        r.error
                            .unwrap_or_else(|| "Ainda não foi possível ler.".into()),
                    );
                }
            });
        };
        return rsx! {
            div { class: "lock-screen", role: "dialog", "aria-modal": "true", "aria-label": "Preferências de segurança ilegíveis",
                div { class: "lock-card",
                    div { class: "lock-icon", Icon { svg: icons::ALERT_TRIANGLE, size: 26 } }
                    h2 { "Não foi possível verificar o PIN" }
                    p { "As preferências de segurança deste computador não puderam ser lidas (proteção do Windows indisponível ou arquivo corrompido). Por segurança o app continua bloqueado." }
                    div { class: "lock-error", role: "alert", "{error}" }
                    if confirm_purge() {
                        p { "A purga apaga a sessão salva, o PIN e os dados locais. Você vai precisar entrar de novo." }
                        button { r#type: "button", class: "btn lock-btn lock-btn-danger", disabled: busy(), onclick: purge,
                            span { if busy() { "Apagando..." } else { "Apagar tudo e recomeçar" } }
                        }
                        button { r#type: "button", class: "btn lock-btn lock-btn-ghost", disabled: busy(), onclick: move |_| confirm_purge.set(false),
                            span { "Voltar" }
                        }
                    } else {
                        button { r#type: "button", class: "btn lock-btn", disabled: busy(), onclick: retry,
                            Icon { svg: icons::REFRESH_CW, size: 16 }
                            span { if busy() { "Tentando..." } else { "Tentar de novo" } }
                        }
                        button { r#type: "button", class: "btn lock-btn lock-btn-ghost", disabled: busy(), onclick: move |_| confirm_purge.set(true),
                            span { "Purga de pânico" }
                        }
                    }
                }
                LockWindowBar {}
            }
        };
    }

    let waiting = wait_ms() > 0.0;
    // O erro (por exemplo, purga incompleta) não some durante a espera.
    let message = match (waiting, error().is_empty()) {
        (true, true) => format!(
            "Muitas tentativas. Aguarde {} s.",
            (wait_ms() / 1000.0).ceil()
        ),
        (true, false) => format!(
            "{} Muitas tentativas. Aguarde {} s.",
            error(),
            (wait_ms() / 1000.0).ceil()
        ),
        (false, _) => error(),
    };
    rsx! {
        div { class: "lock-screen", role: "dialog", "aria-modal": "true", "aria-label": "App bloqueado",
            form {
                class: "lock-card",
                onsubmit: move |e| {
                    e.prevent_default();
                    let value = pin.peek().clone();
                    if value.is_empty() || *busy.peek() || *wait_ms.peek() > 0.0 {
                        return;
                    }
                    busy.set(true);
                    spawn(async move {
                        let r = session.security("security_unlock", json!({ "pin": value })).await;
                        busy.set(false);
                        pin.set(String::new());
                        if !r.success {
                            error.set(r.error.unwrap_or_else(|| "PIN incorreto.".into()));
                            if let Some(ms) = r.retry_after_ms {
                                wait_ms.set(ms);
                            }
                        }
                    });
                },
                div { class: "lock-icon", Icon { svg: icons::LOCK, size: 26 } }
                h2 { "YiMusic bloqueado" }
                p { "Digite seu PIN para continuar." }
                input {
                    id: "lock-pin",
                    r#type: "password",
                    inputmode: "text",
                    autocomplete: "off",
                    spellcheck: "false",
                    maxlength: "32",
                    value: "{pin}",
                    oninput: move |e| {
                        pin.set(e.value());
                        if !error.peek().is_empty() {
                            error.set(String::new());
                        }
                    },
                    "aria-label": "PIN",
                    "aria-invalid": "{!error().is_empty()}",
                    "aria-describedby": "lock-error",
                    disabled: busy() || waiting,
                }
                div { class: "lock-error", id: "lock-error", role: "alert",
                    if !message.is_empty() {
                        Icon { svg: icons::ALERT_TRIANGLE, size: 16 }
                    }
                    span { "{message}" }
                }
                button { r#type: "submit", class: "btn lock-btn", disabled: pin().is_empty() || busy() || waiting,
                    Icon { svg: icons::UNLOCK, size: 16 }
                    span { if busy() { "Verificando..." } else { "Desbloquear" } }
                }
                if confirm_purge() {
                    p { "A purga apaga a sessão salva, o PIN e os dados locais sem pedir o PIN. Você vai precisar entrar de novo." }
                    button { r#type: "button", class: "btn lock-btn lock-btn-danger", disabled: busy(), onclick: purge,
                        span { if busy() { "Apagando..." } else { "Apagar tudo e recomeçar" } }
                    }
                    button { r#type: "button", class: "btn lock-btn lock-btn-ghost", disabled: busy(), onclick: move |_| confirm_purge.set(false),
                        span { "Voltar" }
                    }
                } else {
                    button { r#type: "button", class: "btn lock-btn lock-btn-ghost", disabled: busy(), onclick: move |_| confirm_purge.set(true),
                        span { "Purga de pânico" }
                    }
                }
            }
            LockWindowBar {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_purge_lists_failed_steps() {
        let report =
            json!({ "success": false, "vault": true, "appSession": false, "lockSettings": false });
        let msg = incomplete_purge_message(&report);
        assert!(msg.contains("dados do app, PIN"), "{msg}");
        assert!(
            incomplete_purge_message(&json!({ "success": false })).contains("etapa desconhecida")
        );
    }
}
