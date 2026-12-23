use dioxus::prelude::*;
use serde::Deserialize;

use crate::bridge;
use crate::components::shared::{open_external, ThemeToggle};
use crate::downloads::{format_bytes, DlState};
use crate::icons::{self, Icon};
use crate::toast::{Kind, Toasts};

const YTM_URL: &str = "https://music.youtube.com/";
const DEVICES_URL: &str = "https://myaccount.google.com/device-activity";

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct VaultStatus {
    vault_present: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Purge {
    success: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Erase {
    Session,
    Downloads,
}

impl Erase {
    fn warning(self) -> &'static str {
        match self {
            Self::Session => "Apaga deste computador a sessão antiga, o histórico, as curtidas e as playlists locais. Não dá para desfazer. A sessão no Google só termina pela página de dispositivos da sua conta.",
            Self::Downloads => "Apaga deste computador todas as faixas baixadas. Não dá para desfazer.",
        }
    }
}

fn downloads_label(count: usize, bytes: u64) -> String {
    let noun = if count == 1 {
        "faixa baixada"
    } else {
        "faixas baixadas"
    };
    format!("{count} {noun} ({})", format_bytes(bytes))
}

#[component]
pub fn ContainedScreen() -> Element {
    let toasts = use_context::<Toasts>();
    let mut vault = use_signal(|| false);
    let mut downloads = use_signal(|| (0usize, 0u64));
    let mut asking = use_signal(|| None::<Erase>);
    let mut busy = use_signal(|| false);

    let refresh = move || async move {
        if let Ok(s) = bridge::invoke0::<VaultStatus>("auth_security_status").await {
            vault.set(s.vault_present);
        }
        if let Ok(s) = bridge::invoke0::<DlState>("downloads_list").await {
            downloads.set((s.tracks.len(), s.total_bytes));
        }
    };
    use_hook(move || {
        spawn(refresh());
    });

    let mut erase = move |what: Erase| {
        busy.set(true);
        spawn(async move {
            let done = match what {
                Erase::Session => bridge::invoke0::<Purge>("auth_logout")
                    .await
                    .is_ok_and(|r| r.success),
                Erase::Downloads => bridge::invoke0::<DlState>("downloads_clear")
                    .await
                    .is_ok_and(|s| s.tracks.is_empty()),
            };
            refresh().await;
            if done {
                toasts.show("Dados apagados deste computador.", Kind::Success);
            } else {
                toasts.show(
                    "Nem tudo foi apagado. Feche o app e tente de novo.",
                    Kind::Error,
                );
            }
            asking.set(None);
            busy.set(false);
        });
    };

    let (count, bytes) = downloads();
    rsx! {
        div { class: "google-login-viewport",
            ThemeToggle { class: "theme-toggle-corner" }
            main { class: "lg-card animate-fade-in", id: "contained-screen",
                div { class: "lg-brand",
                    h1 { "YiMusic" }
                    p { "App independente, sem vínculo com o Google ou o YouTube." }
                }
                div { class: "lg-alert warn", role: "status",
                    Icon { svg: icons::INFO, size: 17 }
                    span { "Login, reprodução, downloads e sincronização estão desativados nesta versão enquanto o app migra para as APIs oficiais." }
                }
                button {
                    r#type: "button",
                    class: "btn btn--secondary lg-secondary-btn",
                    id: "btn-open-ytm",
                    onclick: move |_| open_external(YTM_URL.into()),
                    Icon { svg: icons::EXTERNAL_LINK, size: 15 }
                    span { "Abrir o YouTube Music no navegador" }
                }
                if let Some(what) = asking() {
                    div { class: "lg-alert error", role: "alert",
                        Icon { svg: icons::ALERT_TRIANGLE, size: 17 }
                        span { "{what.warning()}" }
                    }
                    button {
                        r#type: "button",
                        class: "btn btn--secondary lg-secondary-btn",
                        disabled: busy(),
                        onclick: move |_| erase(what),
                        Icon { svg: icons::TRASH2, size: 15 }
                        span { if busy() { "Apagando..." } else { "Apagar" } }
                    }
                    button {
                        r#type: "button",
                        class: "btn btn--ghost lg-ghost-btn",
                        disabled: busy(),
                        onclick: move |_| asking.set(None),
                        "Cancelar"
                    }
                } else {
                    if vault() {
                        p { class: "lg-security",
                            Icon { svg: icons::LOCK, size: 16 }
                            span { "Há uma sessão antiga do Google guardada e criptografada neste computador. O app não a usa mais." }
                        }
                        button {
                            r#type: "button",
                            class: "btn btn--ghost lg-ghost-btn",
                            id: "btn-erase-session",
                            onclick: move |_| asking.set(Some(Erase::Session)),
                            "Apagar sessão e dados da conta"
                        }
                        button {
                            r#type: "button",
                            class: "btn btn--ghost lg-ghost-btn",
                            onclick: move |_| open_external(DEVICES_URL.into()),
                            "Ver dispositivos na conta Google"
                        }
                    }
                    if count > 0 {
                        p { class: "lg-security",
                            Icon { svg: icons::INFO, size: 16 }
                            span { "{downloads_label(count, bytes)} de procedência não verificada. Continuam no disco, mas não tocam." }
                        }
                        button {
                            r#type: "button",
                            class: "btn btn--ghost lg-ghost-btn",
                            id: "btn-erase-downloads",
                            onclick: move |_| asking.set(Some(Erase::Downloads)),
                            "Apagar faixas baixadas"
                        }
                    }
                }
            }
            footer { class: "lg-footer", "YiMusic • por Junior" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_label_agrees_in_number() {
        assert!(downloads_label(1, 0).starts_with("1 faixa baixada ("));
        assert!(downloads_label(3, 0).starts_with("3 faixas baixadas ("));
    }
}
