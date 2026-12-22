use dioxus::prelude::*;

use crate::session::Session;
use crate::toast::{Kind, Toasts};

#[component]
pub fn SecurityPanel() -> Element {
    let session = use_context::<Session>();
    let toasts = use_context::<Toasts>();
    let lyrics_external = session.prefs.read().lyrics_external;

    rsx! {
        div { class: "sp-panel",
            label { class: "sp-check",
                input {
                    r#type: "checkbox",
                    checked: lyrics_external,
                    onchange: move |e| {
                        let on = e.checked();
                        spawn(async move {
                            if let Err(e) = session.set_lyrics_external(on).await {
                                toasts.show(e, Kind::Error);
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
