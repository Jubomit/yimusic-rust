use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;

use crate::bridge;
use crate::components::login::{GoogleLogo, LoginDialog};
use crate::components::shared::Avatar;
use crate::dom::ModalA11y;
use crate::icons::{self, Icon};
use crate::session::Session;
use crate::state::{Player, SessionCheck};
use crate::toast::{Kind, Toasts};

const DIALOG_ID: &str = "account-dialog";

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PurgeReport {
    success: bool,
    vault: bool,
    app_session: bool,
}

#[component]
pub fn AccountModal() -> Element {
    let mut player = use_context::<Player>();
    let session = use_context::<Session>();
    let toasts = use_context::<Toasts>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut confirm_panic = use_signal(|| false);
    let mut purging = use_signal(|| false);
    let mut relogin = use_signal(|| false);
    let check = *player.check.read();
    let account = session.account.read().clone();
    let Some(acc) = account.filter(|_| !relogin()) else {
        return rsx! {
            LoginDialog {}
        };
    };
    let syncing = *session.syncing.read();
    let mut close = move || player.show_account_modal.set(false);

    let leave = move |forget: bool| {
        spawn_forever(async move {
            let command = if forget {
                "auth_logout"
            } else {
                "auth_disconnect"
            };
            match bridge::invoke0::<PurgeReport>(command).await {
                Ok(r) if r.vault && r.app_session => {
                    session.disconnect();
                    if !r.success {
                        toasts.show("Você saiu, mas restaram arquivos temporários do navegador neste computador.", Kind::Info);
                    }
                }
                Ok(_) => toasts.show(
                    "A sessão salva não foi apagada. Tente de novo antes de desconectar.",
                    Kind::Error,
                ),
                Err(err) => toasts.show(
                    format!(
                        "Não foi possível desconectar com segurança: {}",
                        err.message
                    ),
                    Kind::Error,
                ),
            }
        });
    };
    let panic = move |_| {
        purging.set(true);
        spawn_forever(async move {
            let ok = bridge::invoke0::<PurgeReport>("auth_panic_purge")
                .await
                .is_ok_and(|r| r.success);
            if ok {
                if let Some(w) = web_sys::window() {
                    let _ = w.location().reload();
                }
            } else {
                session.disconnect();
                session.refresh_prefs().await;
                toasts.show("A purga não conseguiu apagar o cofre. Feche o app e apague vault.rs.enc e vault.paused.enc manualmente.", Kind::Error);
                if let Ok(mut p) = purging.try_write() {
                    *p = false;
                }
            }
        });
    };

    rsx! {
        div { class: "modal-backdrop account-modal-backdrop", onclick: move |_| close(),
            div {
                id: DIALOG_ID,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Conta",
                class: "modal-card account-modal-card am-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(DIALOG_ID, move || player.show_account_modal.set(false)))),
                div { class: "am-head",
                    div { class: "am-head-title",
                        GoogleLogo { size: 18 }
                        span { "Conta do YouTube Music" }
                    }
                    button { class: "icon-btn am-close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "am-body",
                    div { class: "am-profile",
                        div { class: "am-avatar-wrap",
                            Avatar { src: acc.avatar.clone(), alt: acc.name.clone(), class: "am-avatar", size: 32 }
                            span { class: "am-dot", title: "Sincronização ativa" }
                        }
                        div { class: "am-who",
                            div { class: "am-name-row",
                                h2 { class: "am-name", "{acc.name}" }
                                if check == SessionCheck::Confirmed && acc.is_premium == Some(true) {
                                    span { class: "am-premium", Icon { svg: icons::CROWN, size: 11 } "Premium" }
                                }
                            }
                            if !acc.email.is_empty() {
                                span { class: "am-email", "{acc.email}" }
                            }
                        }
                    }
                    if check.lost() {
                        div { class: "am-expired", role: "status",
                            span { "O YouTube Music não reconhece mais sua conta. Suas curtidas e seu histórico continuam salvos." }
                            button { r#type: "button", class: "btn btn--primary am-btn am-relogin", onclick: move |_| relogin.set(true),
                                Icon { svg: icons::LOG_IN, size: 14 }
                                span { "Entrar de novo" }
                            }
                        }
                    } else if check == SessionCheck::Confirmed && acc.is_premium == Some(false) {
                        p { class: "am-free-note", "Conta sem Premium: algumas faixas podem ter anúncios." }
                    }
                    div { class: "am-stats",
                        div { class: "am-stat",
                            span { class: "am-stat-value", Icon { svg: icons::LIST_MUSIC, size: 16 } "{acc.synced_playlists}" }
                            span { class: "am-stat-label", "Playlists" }
                        }
                        div { class: "am-stat",
                            span { class: "am-stat-value", Icon { svg: icons::HEART, size: 16 } "{acc.synced_likes}" }
                            span { class: "am-stat-label", "Curtidas" }
                        }
                        div { class: "am-stat",
                            span { class: "am-stat-value", Icon { svg: icons::CLOCK, size: 16 } "Auto" }
                            span { class: "am-stat-label", "Histórico" }
                        }
                    }
                    div { class: "am-sync",
                        span { class: "am-sync-text",
                            "Última sincronização: "
                            strong { "{session.last_sync}" }
                        }
                        button { class: "btn btn--secondary am-btn", disabled: syncing, onclick: move |_| session.sync_library(),
                            Icon { svg: icons::REFRESH_CW, size: 14, class: if syncing { "animate-spin" } else { "" } }
                            span { if syncing { "Sincronizando..." } else { "Sincronizar" } }
                        }
                    }
                    div { class: "am-security",
                        Icon { svg: icons::SHIELD_CHECK, size: 18 }
                        div {
                            strong { "Protegido por Windows DPAPI" }
                            span { "Sessão em cofre selado (" code { "vault.rs.enc" } ") ligado a esta conta do Windows." }
                        }
                    }
                    if confirm_panic() {
                        div { class: "am-confirm animate-slide-down",
                            strong { Icon { svg: icons::ALERT_TRIANGLE, size: 16 } "Confirmar purga de emergência?" }
                            p { "Sobrescreve o cofre e os dados locais antes de apagar e desconecta você deste app. A sessão no Google só termina pela página de dispositivos da sua conta." }
                            div { class: "am-confirm-actions",
                                button { r#type: "button", class: "btn btn--secondary am-btn", onclick: move |_| confirm_panic.set(false), "Cancelar" }
                                button { r#type: "button", class: "btn am-btn am-btn-danger-solid", disabled: purging(), onclick: panic,
                                    if purging() { "Destruindo..." } else { "Sim, destruir tudo" }
                                }
                            }
                        }
                    }
                }
                div { class: "am-foot",
                    span { class: "am-foot-note", "YiMusic Desktop • Jubo" }
                    div { class: "am-foot-actions",
                        if !confirm_panic() {
                            button {
                                r#type: "button",
                                class: "am-link danger",
                                title: "Destruição segura emergencial de credenciais locais",
                                onclick: move |_| confirm_panic.set(true),
                                Icon { svg: icons::TRASH2, size: 14 }
                                span { "Purga de pânico" }
                            }
                        }
                        button {
                            r#type: "button",
                            class: "am-link",
                            id: "btn-account-forget",
                            title: "Apaga a sessão deste computador e a encerra no Google",
                            onclick: move |_| leave(true),
                            Icon { svg: icons::X, size: 14 }
                            span { "Sair e esquecer" }
                        }
                        if check != SessionCheck::Expired {
                            button {
                                r#type: "button",
                                class: "am-link",
                                id: "btn-account-disconnect",
                                title: "Guarda a sessão neste computador para você voltar com um clique",
                                onclick: move |_| leave(false),
                                Icon { svg: icons::LOG_OUT, size: 14 }
                                span { "Desconectar" }
                            }
                        }
                    }
                }
            }
        }
    }
}
