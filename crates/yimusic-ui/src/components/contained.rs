use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use yimusic_types::store_keys;

use crate::bridge;
use crate::components::shared::{open_external, EmptyState};
use crate::downloads::{format_bytes, DlState};
use crate::icons;
use crate::toast::{Kind, Toasts};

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

const LIBRARY_KEYS: [&str; 8] = [
    store_keys::LOCAL_PLAYLISTS,
    store_keys::YOUTUBE_LINKS,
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
            Self::Session => "Sai da conta neste computador e apaga o histórico e as curtidas que vieram dela. Suas músicas e playlists locais ficam. A sessão no Google só termina pela página de dispositivos da sua conta.",
            Self::Downloads => "Apaga deste computador todas as faixas baixadas. Não dá para desfazer.",
            Self::Library => "Apaga deste computador o histórico, as curtidas, as playlists locais e os links do YouTube. Não dá para desfazer. Se você usa a sincronização, a limpeza pode valer também para os outros aparelhos quando ela voltar.",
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

#[derive(Clone, Copy)]
pub struct Stored {
    vault: Signal<bool>,
    library: Signal<bool>,
    downloads: Signal<(usize, u64)>,
    asking: Signal<Option<Erase>>,
    busy: Signal<bool>,
}

impl Stored {
    pub fn new() -> Self {
        Self {
            vault: Signal::new(false),
            library: Signal::new(false),
            downloads: Signal::new((0, 0)),
            asking: Signal::new(None),
            busy: Signal::new(false),
        }
    }
}

#[component]
pub fn StoredView() -> Element {
    let toasts = use_context::<Toasts>();
    let data = use_context::<crate::userdata::UserData>();
    let player = use_context::<crate::state::Player>();
    let session = use_context::<crate::session::Session>();
    let playlists = use_context::<crate::playlists::Playlists>();
    let Stored {
        mut vault,
        mut library,
        mut downloads,
        mut asking,
        mut busy,
    } = use_context::<Stored>();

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
        spawn(async move {
            if !*busy.peek() {
                asking.set(None);
            }
            refresh().await;
        });
    });

    let erase = move |what: Erase| {
        if *busy.peek() {
            return;
        }
        busy.set(true);
        spawn_forever(async move {
            let result = run_erase(what).await;
            if result.is_ok() && what == Erase::Session {
                session.disconnect();
            }
            if result.is_ok() && what == Erase::Library {
                data.reset();
                let mut links = player.links.list;
                links.set(Vec::new());
                let mut lists = playlists.list;
                lists.set(Vec::new());
            }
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
        div { class: "stored-view", id: "stored-view",
            div { class: "section-header",
                div {
                    h1 { class: "section-title", "Dados guardados" }
                    p { class: "youtube-lead",
                        "O que o app guarda neste computador fica aqui até você apagar."
                    }
                }
            }
            if vault() || count > 0 || library() {
                section { class: "contained-stored", "aria-label": "Guardado neste computador",
                    ul {
                        if vault() {
                            StoredRow { what: Erase::Session, title: "Sessão do Google", asking, busy, on_erase: erase,
                                "Criptografada neste computador. "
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
                                "{format_bytes(bytes)} em disco."
                            }
                        }
                        if library() {
                            StoredRow { what: Erase::Library, title: "Histórico, curtidas e playlists", asking, busy, on_erase: erase,
                                "Inclui o que você ouve e curte agora e os links do YouTube. Ficam só aqui até você apagar."
                            }
                        }
                    }
                }
            } else {
                EmptyState { icon: icons::SHIELD_CHECK, title: "Nada guardado", text: "Não há sessão, downloads nem listas neste computador." }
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
