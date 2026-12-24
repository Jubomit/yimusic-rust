use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::json;
use yimusic_types::Account;

use crate::bridge;
use crate::components::shared::{open_external, Avatar};
use crate::dom::sleep_ms;
use crate::dom::ModalA11y;
use crate::icons::{self, Icon};
use crate::session::{is_account_valid, Session};
use crate::state::Player;
use crate::toast::{Kind, Toasts};

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct LoginResult {
    success: bool,
    cancelled: bool,
    reason: String,
    error: String,
    account: Option<Account>,
}

const LOGIN_DIALOG: &str = "login-dialog";
const GOOGLE_LOGO: &str = r##"<path fill="#EA4335" d="M12 5c1.6 0 3 .6 4.1 1.7l3.1-3.1C17.3 1.8 14.8 1 12 1 7.5 1 3.7 3.6 1.9 7.3l3.7 2.9C6.5 7.4 9 5 12 5z"/><path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.6h6.5c-.3 1.5-1.1 2.8-2.4 3.7l3.7 2.9c2.2-2 3.7-5 3.7-8.9z"/><path fill="#FBBC05" d="M5.6 14.8c-.2-.7-.4-1.5-.4-2.3s.2-1.6.4-2.3L1.9 7.3C.7 9.7 0 12.3 0 15.1c0 2.8.7 5.4 1.9 7.8l3.7-2.9z"/><path fill="#34A853" d="M12 23.5c3.2 0 6-1.1 8-3l-3.7-2.9c-1.1.7-2.5 1.2-4.3 1.2-3 0-5.5-2.4-6.4-5.2L1.9 16.5C3.7 20.2 7.5 23.5 12 23.5z"/>"##;

#[component]
pub fn GoogleLogo(#[props(default = 22)] size: u32) -> Element {
    rsx! {
        svg { width: "{size}", height: "{size}", view_box: "0 0 24 24", "aria-hidden": "true", dangerous_inner_html: GOOGLE_LOGO }
    }
}

#[component]
fn CookieImportForm(loading: Signal<bool>, step: Signal<String>, error: Signal<String>) -> Element {
    let session = use_context::<Session>();
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let mut cookie = use_signal(String::new);
    let (mut loading, mut step, mut error) = (loading, step, error);
    let text = cookie();
    let has_tokens =
        text.contains("SAPISID") || text.contains("SID") || text.contains("__Secure-3PAPISID");
    let is_loading = loading();
    let validating_label = if step().is_empty() {
        "Validando...".to_owned()
    } else {
        step()
    };
    rsx! {
        div { class: "lg-advanced-body animate-fade-in",
            ol { class: "lg-cookie-steps",
                li {
                    "Abra o "
                    button { r#type: "button", class: "lg-link-btn", onclick: move |_| open_external("https://music.youtube.com".into()),
                        "music.youtube.com "
                        Icon { svg: icons::EXTERNAL_LINK, size: 12 }
                    }
                    " já logado."
                }
                li { "Abra o DevTools (" kbd { "F12" } ") → aba " strong { "Rede" } " e recarregue (" kbd { "F5" } ")." }
                li { "Copie o cabeçalho " code { "Cookie:" } " de qualquer requisição." }
            }
            form {
                class: "lg-cookie-form",
                onsubmit: move |e| {
                    e.prevent_default();
                    let trimmed = cookie.peek().trim().to_owned();
                    if trimmed.is_empty() {
                        error.set("Por favor, cole os cookies de autenticação do YouTube Music.".into());
                        return;
                    }
                    let tokens = trimmed.contains("SAPISID") || trimmed.contains("SID") || trimmed.contains("__Secure-3PAPISID");
                    if !tokens && trimmed.len() < 20 {
                        error.set("O cookie informado parece incompleto. Ele deve conter os tokens SAPISID ou SID.".into());
                        return;
                    }
                    loading.set(true);
                    error.set(String::new());
                    step.set("Validando credenciais com o cofre de segurança...".into());
                    spawn(async move {
                        match bridge::invoke::<_, Account>("auth_import_cookie", &json!({ "cookie": trimmed })).await {
                            Ok(acc) if is_account_valid(&acc) => {
                                step.set("Autenticado! Sincronizando...".into());
                                sleep_ms(500).await;
                                if session.connect(acc) {
                                    player.show_account_modal.set(false);
                                    toasts.show("Conta conectada", Kind::Success);
                                }
                            }
                            Ok(_) => error.set("O Google não confirmou este cookie (sessão expirada ou inválida).".into()),
                            Err(e) => error.set(e.message),
                        }
                        loading.set(false);
                        step.set(String::new());
                    });
                },
                div { class: "lg-cookie-toolbar",
                    label { r#for: "lg-cookie-input", "Linha de cookies" }
                    div { class: "lg-cookie-tools",
                        if has_tokens {
                            span { class: "lg-token-ok", Icon { svg: icons::CHECK_CIRCLE2, size: 13 } " Tokens detectados" }
                        }
                        if !text.is_empty() {
                            button {
                                r#type: "button",
                                class: "btn btn--ghost btn--sm lg-mini-btn",
                                disabled: is_loading,
                                onclick: move |_| {
                                    cookie.set(String::new());
                                    error.set(String::new());
                                },
                                Icon { svg: icons::TRASH2, size: 13 }
                                " Limpar"
                            }
                        }
                    }
                }
                textarea {
                    id: "lg-cookie-input",
                    rows: "3",
                    placeholder: "SAPISID=...; __Secure-3PAPISID=...; SID=...",
                    value: "{text}",
                    oninput: move |e| {
                        cookie.set(e.value());
                        error.set(String::new());
                    },
                    class: "lg-textarea custom-scrollbar",
                    disabled: is_loading,
                }
                button { r#type: "submit", class: "btn btn--secondary lg-secondary-btn", disabled: is_loading || text.trim().is_empty(),
                    if is_loading {
                        Icon { svg: icons::REFRESH_CW, size: 15, class: "animate-spin" }
                        span { "{validating_label}" }
                    } else {
                        Icon { svg: icons::LOCK, size: 15 }
                        span { "Importar sessão" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn LoginDialog() -> Element {
    let mut player = use_context::<Player>();
    let toasts = use_context::<Toasts>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut session = use_context::<Session>();
    let mut loading = use_signal(|| false);
    let mut step = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut advanced = use_signal(|| false);
    let mut browser_active = use_signal(|| false);
    let mut paused = use_signal(|| None::<Account>);
    let mut resuming = use_signal(|| false);

    use_hook(move || {
        spawn(async move {
            if let Ok(found) = bridge::invoke0::<Option<Account>>("auth_paused_account").await {
                paused.set(found);
            }
        });
        spawn(async move {
            let _ = bridge::listen_forever("auth:browser-login-progress", move |s: String| {
                if browser_active.try_peek().is_ok_and(|a| *a) {
                    if let Ok(mut w) = step.try_write() {
                        *w = s;
                    }
                }
            })
            .await;
        });
    });

    let browser_login = move |_| {
        loading.set(true);
        error.set(String::new());
        session.notice.set(String::new());
        browser_active.set(true);
        step.set("Aguardando login no navegador...".into());
        spawn(async move {
            let res = bridge::invoke0::<LoginResult>("auth_browser_login").await;
            match res {
                Ok(r) if r.success => match r.account.filter(is_account_valid) {
                    Some(acc) => {
                        step.set("Sessão autenticada! Sincronizando biblioteca...".into());
                        sleep_ms(400).await;
                        if session.connect(acc) {
                            player.show_account_modal.set(false);
                            toasts.show("Conta conectada", Kind::Success);
                        }
                    }
                    None => error.set("O Google confirmou o login, mas o perfil recebido é inválido. Tente de novo.".into()),
                },
                Ok(r) => {
                    if !r.cancelled && !r.error.is_empty() {
                        error.set(r.error);
                        if r.reason == "no-browser" || r.reason == "launch-failed" {
                            advanced.set(true);
                        }
                    }
                }
                Err(e) => error.set(if e.message.is_empty() { "Não foi possível comunicar com o serviço de autenticação.".into() } else { e.message }),
            }
            loading.set(false);
            step.set(String::new());
            browser_active.set(false);
        });
    };

    let resume = move |_| {
        loading.set(true);
        resuming.set(true);
        error.set(String::new());
        session.notice.set(String::new());
        spawn_forever(async move {
            let failed = match bridge::invoke0::<LoginResult>("auth_resume").await {
                Ok(r) if r.success => match r.account.filter(is_account_valid) {
                    Some(acc) if session.connect(acc.clone()) => {
                        player.show_account_modal.set(false);
                        toasts.show("Conta conectada", Kind::Success);
                        return;
                    }
                    _ => "O perfil recebido é inválido. Entre com o Google.".to_owned(),
                },
                Ok(r) => r.error,
                Err(e) => e.message,
            };
            if let Ok(mut w) = error.try_write() {
                *w = failed;
            }
            if let Ok(mut w) = loading.try_write() {
                *w = false;
            }
            if let Ok(mut w) = resuming.try_write() {
                *w = false;
            }
        });
    };
    let forget = move |_| {
        spawn(async move {
            match bridge::invoke0::<()>("auth_forget_paused").await {
                Ok(()) => {
                    paused.set(None);
                    error.set(String::new());
                }
                Err(e) => error.set(format!("A sessão guardada não foi apagada: {}", e.message)),
            }
        });
    };

    let mut close = move || {
        if *browser_active.peek() {
            spawn_forever(async {
                let _ = bridge::invoke0::<()>("auth_cancel_browser_login").await;
            });
        }
        player.show_account_modal.set(false);
    };
    let notice = session.notice.read().clone();
    let is_loading = loading();
    let main_label = if (!is_loading || resuming()) && paused.read().is_some() {
        "Usar outra conta do Google".to_owned()
    } else if !is_loading {
        "Entrar com o Google".to_owned()
    } else if step().is_empty() {
        "Autenticando...".to_owned()
    } else {
        step()
    };
    rsx! {
        div { class: "modal-backdrop account-modal-backdrop", onclick: move |_| close(),
            div {
                id: LOGIN_DIALOG,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Entrar no YouTube Music",
                "data-no-media-keys": "true",
                class: "modal-card lg-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(LOGIN_DIALOG, move || player.show_account_modal.set(false)))),
                button { r#type: "button", class: "icon-btn am-close lg-close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| close(),
                    Icon { svg: icons::X, size: 18 }
                }
                div { class: "lg-brand",
                    h2 { "Conectar o YouTube Music" }
                    p { "Traga sua biblioteca, busca e recomendações. Suas músicas locais continuam funcionando sem conta." }
                }
                if !notice.is_empty() {
                    div { class: "lg-alert warn animate-slide-down", role: "status",
                        Icon { svg: icons::INFO, size: 17 }
                        span { "{notice}" }
                    }
                }
                if !error().is_empty() {
                    div { class: "lg-alert error animate-slide-down", role: "alert",
                        Icon { svg: icons::ALERT_CIRCLE, size: 17 }
                        span { "{error}" }
                    }
                }
                if let Some(acc) = paused() {
                    div { class: "lg-paused",
                        button { r#type: "button", class: "lg-resume", id: "btn-resume-account", disabled: is_loading, onclick: resume,
                            Avatar { src: acc.avatar.clone(), class: "lg-resume-avatar", size: 20 }
                            span { class: "lg-resume-text",
                                strong {
                                    if resuming() {
                                        "Conectando..."
                                    } else if acc.name.trim().is_empty() {
                                        "Continuar com a conta anterior"
                                    } else {
                                        "Continuar como {acc.name}"
                                    }
                                }
                                if !acc.email.is_empty() {
                                    span { "{acc.email}" }
                                }
                            }
                            if resuming() {
                                Icon { svg: icons::REFRESH_CW, size: 18, class: "animate-spin" }
                            }
                        }
                        button {
                            r#type: "button",
                            class: "icon-btn",
                            id: "btn-forget-account",
                            title: "Esquecer esta conta",
                            "aria-label": "Esquecer esta conta",
                            disabled: is_loading,
                            onclick: forget,
                            Icon { svg: icons::TRASH2, size: 16 }
                        }
                    }
                }
                button { r#type: "button", class: "google-btn-official", id: "btn-google-login-native", disabled: is_loading, onclick: browser_login,
                    if is_loading && !resuming() {
                        Icon { svg: icons::REFRESH_CW, size: 20, class: "animate-spin" }
                    } else {
                        GoogleLogo {}
                    }
                    span { "{main_label}" }
                }
                if browser_active() {
                    p { class: "lg-security",
                        Icon { svg: icons::INFO, size: 16 }
                        span { "Faça login na janela do navegador. O app continua sozinho quando detectar a sessão." }
                    }
                    button {
                        r#type: "button",
                        class: "btn btn--ghost lg-ghost-btn",
                        id: "btn-cancel-browser-login",
                        onclick: move |_| {
                            spawn(async move {
                                let _ = bridge::invoke0::<()>("auth_cancel_browser_login").await;
                            });
                        },
                        "Cancelar login no navegador"
                    }
                }
                p { class: "lg-security",
                    Icon { svg: icons::LOCK, size: 16 }
                    span { "O login acontece no seu navegador. Sessão criptografada neste computador." }
                }
                div { class: "lg-advanced",
                    button {
                        r#type: "button",
                        class: if advanced() { "lg-advanced-toggle open" } else { "lg-advanced-toggle" },
                        "aria-expanded": "{advanced()}",
                        onclick: move |_| advanced.toggle(),
                        Icon { svg: icons::KEY_ROUND, size: 13 }
                        span { "Opções avançadas" }
                        Icon { svg: icons::CHEVRON_DOWN, size: 14 }
                    }
                    if advanced() {
                        CookieImportForm { loading, step, error }
                    }
                }
            }
        }
    }
}
