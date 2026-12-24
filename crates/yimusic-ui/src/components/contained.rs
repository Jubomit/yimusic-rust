use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use yimusic_types::store_keys;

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
#[serde(default, rename_all = "camelCase")]
struct Purge {
    success: bool,
    vault: bool,
    browser_profiles: bool,
}

const LIBRARY_KEYS: [&str; 6] = [
    store_keys::HISTORY,
    store_keys::LIKED,
    store_keys::PRIVATE_PLAYLISTS,
    store_keys::SAVED_PLAYLISTS,
    store_keys::SEARCH_HISTORY,
    store_keys::LYRICS_OFFSETS,
];

const PARTIAL: &str = "Nem tudo foi apagado. Feche o app e tente de novo.";

#[derive(Clone, Copy, PartialEq)]
enum Erase {
    Session,
    Downloads,
    Library,
}

impl Erase {
    fn warning(self) -> &'static str {
        match self {
            Self::Session => "Apaga deste computador a sessão antiga, o histórico, as curtidas e as playlists locais. Não dá para desfazer. A sessão no Google só termina pela página de dispositivos da sua conta.",
            Self::Downloads => "Apaga deste computador todas as faixas baixadas. Não dá para desfazer.",
            Self::Library => "Apaga deste computador o histórico, as curtidas e as playlists locais. Não dá para desfazer. Se você usa a sincronização, a limpeza pode valer também para os outros aparelhos quando ela voltar.",
        }
    }

    fn button_id(self) -> &'static str {
        match self {
            Self::Session => "btn-erase-session",
            Self::Downloads => "btn-erase-downloads",
            Self::Library => "btn-erase-library",
        }
    }

    fn done(self) -> &'static str {
        match self {
            Self::Session => "Sessão e dados da conta apagados deste computador.",
            Self::Downloads => "Faixas baixadas apagadas deste computador.",
            Self::Library => "Histórico, curtidas e playlists apagados deste computador.",
        }
    }
}

fn holds_data(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

fn library_present(state: &Map<String, Value>) -> bool {
    LIBRARY_KEYS
        .iter()
        .any(|k| state.get(*k).is_some_and(holds_data))
}

async fn erase_library() -> Result<(), &'static str> {
    let mut failed = false;
    for key in LIBRARY_KEYS {
        failed |= bridge::invoke::<_, ()>("store_remove", &json!({ "key": key }))
            .await
            .is_err();
    }
    if failed {
        Err(PARTIAL)
    } else {
        Ok(())
    }
}

async fn run_erase(what: Erase) -> Result<(), &'static str> {
    match what {
        Erase::Session => match bridge::invoke0::<Purge>("auth_logout").await {
            Ok(r) if r.success => Ok(()),
            Ok(r) if r.vault && !r.browser_profiles => Err("A sessão foi apagada, mas restaram arquivos temporários do navegador. Reinicie o computador e tente de novo."),
            _ => Err(PARTIAL),
        },
        Erase::Downloads => match bridge::invoke0::<DlState>("downloads_clear").await {
            Ok(s) if s.tracks.is_empty() => Ok(()),
            _ => Err(PARTIAL),
        },
        Erase::Library => erase_library().await,
    }
}

fn downloads_label(count: usize) -> String {
    let noun = if count == 1 {
        "faixa baixada"
    } else {
        "faixas baixadas"
    };
    format!("{count} {noun}")
}

#[component]
fn StoredRow(
    what: Erase,
    title: String,
    asking: Signal<Option<Erase>>,
    busy: ReadSignal<bool>,
    on_erase: EventHandler<Erase>,
    children: Element,
) -> Element {
    let mut asking = asking;
    let open = asking() == Some(what);
    rsx! {
        li { class: "contained-row",
            div { class: "contained-row-text",
                strong { "{title}" }
                if open {
                    span { id: "contained-warning", role: "alert", "{what.warning()}" }
                } else {
                    span { {children} }
                }
            }
            if open {
                div { class: "contained-confirm",
                    button {
                        r#type: "button",
                        class: "contained-btn",
                        disabled: busy(),
                        onmounted: move |e| async move {
                            let _ = e.set_focus(true).await;
                        },
                        onclick: move |_| asking.set(None),
                        "Cancelar"
                    }
                    button {
                        r#type: "button",
                        class: "contained-btn is-danger is-solid",
                        id: "btn-confirm-erase",
                        "aria-describedby": "contained-warning",
                        disabled: busy(),
                        onclick: move |_| on_erase.call(what),
                        if busy() { "Apagando..." } else { "Apagar" }
                    }
                }
            } else {
                button {
                    r#type: "button",
                    class: "contained-btn is-danger",
                    id: what.button_id(),
                    "aria-label": "Apagar: {title}",
                    disabled: busy(),
                    onclick: move |_| asking.set(Some(what)),
                    "Apagar"
                }
            }
        }
    }
}

#[component]
pub fn ContainedScreen() -> Element {
    let toasts = use_context::<Toasts>();
    let mut vault = use_signal(|| false);
    let mut library = use_signal(|| false);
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
        if let Ok(Value::Object(s)) = bridge::invoke0::<Value>("store_get_all").await {
            library.set(library_present(&s));
        }
    };
    use_hook(move || {
        spawn(refresh());
    });

    let erase = move |what: Erase| {
        busy.set(true);
        spawn(async move {
            let result = run_erase(what).await;
            refresh().await;
            match result {
                Ok(()) => toasts.show(what.done(), Kind::Success),
                Err(text) => toasts.show(text, Kind::Error),
            }
            asking.set(None);
            busy.set(false);
        });
    };

    let (count, bytes) = downloads();
    rsx! {
        div { class: "contained", id: "contained-screen",
            div { class: "contained-brand", "aria-hidden": "true",
                Icon { svg: icons::PLAY, size: 940, fill: "currentColor", class: "contained-mark" }
            }
            main { class: "contained-main custom-scrollbar",
                div { class: "contained-body",
                    h1 { "O YiMusic está mudando para as APIs oficiais" }
                    p { class: "contained-lead",
                        "Até a mudança terminar, login, reprodução, downloads e sincronização ficam desligados. Suas músicas continuam no YouTube Music."
                    }
                    button {
                        r#type: "button",
                        class: "contained-cta",
                        id: "btn-open-ytm",
                        onclick: move |_| open_external(YTM_URL.into()),
                        Icon { svg: icons::EXTERNAL_LINK, size: 20 }
                        "Abrir o YouTube Music no navegador"
                    }
                    if vault() || count > 0 || library() {
                        section { class: "contained-stored", "aria-labelledby": "contained-stored-title",
                            h2 { id: "contained-stored-title", "Guardado neste computador" }
                            ul {
                                if vault() {
                                    StoredRow { what: Erase::Session, title: "Sessão antiga do Google", asking, busy, on_erase: erase,
                                        "Criptografada. O app não usa mais. "
                                        button {
                                            r#type: "button",
                                            class: "contained-link",
                                            onclick: move |_| open_external(DEVICES_URL.into()),
                                            "Encerrar também no Google"
                                        }
                                    }
                                }
                                if count > 0 {
                                    StoredRow { what: Erase::Downloads, title: downloads_label(count), asking, busy, on_erase: erase,
                                        "{format_bytes(bytes)}. Não tocam nesta versão."
                                    }
                                }
                                if library() {
                                    StoredRow { what: Erase::Library, title: "Histórico, curtidas e playlists", asking, busy, on_erase: erase,
                                        "Ficam só aqui até você apagar."
                                    }
                                }
                            }
                        }
                    }
                }
                footer { class: "contained-footer",
                    p { "App independente, sem vínculo com o Google ou o YouTube." }
                    ThemeToggle {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_label_agrees_in_number() {
        assert_eq!(downloads_label(1), "1 faixa baixada");
        assert_eq!(downloads_label(3), "3 faixas baixadas");
    }

    #[test]
    fn library_row_needs_real_content() {
        let state = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert!(!library_present(&state(
            json!({ "liked": [], "history": null, "theme": "dark" })
        )));
        assert!(library_present(&state(
            json!({ "history": [{ "id": "a" }] })
        )));
        assert!(library_present(&state(
            json!({ "lyrics_offsets": { "a": 1 } })
        )));
    }
}
