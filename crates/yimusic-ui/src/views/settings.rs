use dioxus::prelude::*;
use serde_json::json;
use yimusic_types::SyncStatus;

use crate::bridge;
use crate::components::security_panel::SecurityPanel;
use crate::components::shared::ThemeToggle;
use crate::eq::SleepTimer;
use crate::icons::{self, Icon};
use crate::session::Session;
use crate::state::{Nav, Player, Tab};
use crate::toast::{Kind, Toasts};

#[component]
fn Row(title: &'static str, #[props(into)] desc: String, children: Element) -> Element {
    rsx! {
        div { class: "st-row",
            div { class: "st-row-text",
                strong { "{title}" }
                span { "{desc}" }
            }
            div { class: "st-row-control", {children} }
        }
    }
}

#[component]
fn Switch(checked: bool, label: &'static str, on_change: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "st-switch",
            input { r#type: "checkbox", checked, "aria-label": "{label}", onchange: move |e| on_change.call(e.checked()) }
            span { class: "st-switch-track" }
        }
    }
}

const SLEEP_OPTIONS: [(&str, &str); 7] = [
    ("off", "Desligado"),
    ("15", "15 minutos"),
    ("30", "30 minutos"),
    ("45", "45 minutos"),
    ("60", "1 hora"),
    ("90", "1 h 30 min"),
    ("track", "Fim da faixa atual"),
];

fn post_login_sync_toast(action: &str, result: &Result<(), String>) -> (String, Kind) {
    match result {
        Ok(()) => (format!("{action} e sincronizada."), Kind::Success),
        Err(e) => (
            format!("{action}, mas a sincronização falhou: {e}"),
            Kind::Error,
        ),
    }
}

#[derive(Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AudioDevice {
    id: String,
    name: String,
    is_default: bool,
}

const BLENDS: [(&str, &str); 3] = [
    ("linear", "Linear"),
    ("smooth", "Suave"),
    ("bass", "Troca de graves"),
];

#[component]
fn DeviceSetting() -> Element {
    let mut player = use_context::<Player>();
    let mut devices = use_signal(Vec::<AudioDevice>::new);
    use_hook(move || {
        spawn(async move {
            if let Ok(list) = bridge::invoke0::<Vec<AudioDevice>>("player_devices").await {
                devices.set(list);
            }
        });
    });
    let chosen = player.device.read().clone();
    let missing = !chosen.is_empty() && !devices.read().iter().any(|d| d.id == chosen);
    let main = devices
        .read()
        .iter()
        .find(|d| d.is_default)
        .map_or(String::new(), |d| format!(" ({})", d.name));
    rsx! {
        select {
            class: "st-select st-select--wide",
            id: "audio-device",
            "aria-label": "Saída de áudio",
            onchange: move |e| player.set_device(&e.value()),
            option { value: "", selected: chosen.is_empty(), "Padrão do Windows{main}" }
            for d in devices.read().iter() {
                option { key: "{d.id}", value: "{d.id}", selected: d.id == chosen, "{d.name}" }
            }
            if missing {
                option { value: "{chosen}", selected: true, "Desconectada" }
            }
        }
    }
}

#[component]
fn CrossfadeSetting() -> Element {
    let mut player = use_context::<Player>();
    let secs = *player.crossfade.read();
    let blend = player.blend.read().clone();
    let shown = if secs == 0.0 {
        "Desligado".to_owned()
    } else {
        format!("{secs} s")
    };
    rsx! {
        div { class: "st-inline",
            input {
                r#type: "range",
                id: "crossfade",
                class: "st-range",
                min: "0",
                max: "12",
                step: "1",
                value: "{secs}",
                "aria-label": "Duração do crossfade",
                "aria-valuetext": "{shown}",
                oninput: move |e| {
                    if let Ok(v) = e.value().parse::<f64>() {
                        player.crossfade.set(v);
                    }
                },
                onchange: move |e| {
                    if let Ok(v) = e.value().parse::<f64>() {
                        player.set_crossfade(v);
                    }
                },
            }
            span { class: "st-range-value", "{shown}" }
            select {
                class: "st-select",
                id: "crossfade-style",
                "aria-label": "Estilo do crossfade",
                disabled: secs == 0.0,
                onchange: move |e| player.set_blend(&e.value()),
                for (key, label) in BLENDS {
                    option { key: "{key}", value: key, selected: blend == key, "{label}" }
                }
            }
        }
    }
}

#[component]
fn SleepTimerSetting() -> Element {
    let player = use_context::<Player>();
    let mut tick = use_signal(|| 0u32);
    let timer = *player.sleep_timer.read();
    // `tick` entra nas dependências: sem isso o efeito só rodava quando o
    // timer mudava e o tempo restante parava de atualizar após 15 s.
    let t = tick();
    use_effect(use_reactive!(|(timer, t)| {
        let _ = t;
        if let Some(SleepTimer::At(_)) = timer {
            spawn(async move {
                crate::dom::sleep_ms(15_000).await;
                tick += 1;
            });
        }
    }));
    let (value, left) = match timer {
        None => ("off", 0),
        Some(SleepTimer::EndOfTrack) => ("track", 0),
        Some(SleepTimer::At(at)) => (
            "running",
            ((at - js_sys::Date::now()) / 60_000.0).ceil().max(1.0) as i64,
        ),
    };
    rsx! {
        select {
            class: "st-select",
            "aria-label": "Timer de desligar",
            value,
            onchange: move |e| {
                let v = e.value();
                let t = match v.as_str() {
                    "off" => None,
                    "track" => Some(SleepTimer::EndOfTrack),
                    m => m.parse::<f64>().ok().filter(|m| *m > 0.0).map(|m| SleepTimer::At(js_sys::Date::now() + m * 60_000.0)),
                };
                player.set_sleep_timer(t);
            },
            if value == "running" {
                option { value: "running", disabled: true, selected: true, "Pausa em {left} min" }
            }
            for (v, label) in SLEEP_OPTIONS {
                option { key: "{v}", value: v, selected: value == v, "{label}" }
            }
        }
    }
}

/// Oculto da tela de Configurações: a URL do sync-server e o login da conta
/// YiMusic não ficam mais expostos ao usuário. Troque para `true` para voltar
/// a exibir o card. O backend de sync continua ativo para contas já conectadas.
const CLOUD_SYNC_UI: bool = false;

#[component]
fn CloudSyncCard() -> Element {
    let mut session = use_context::<Session>();
    let toasts = use_context::<Toasts>();
    let mut sync_url = use_signal(String::new);
    let mut sync_busy = use_signal(|| false);
    let mut sync_email = use_signal(String::new);
    let mut sync_password = use_signal(String::new);
    let mut sync_name = use_signal(String::new);
    use_hook(move || {
        spawn(async move {
            session.refresh_cloud_sync().await;
            let url = session.cloud_sync.peek().server_url.clone();
            sync_url.set(url);
        });
    });
    let sync_st = session.cloud_sync.read().clone();
    let sync_who = if sync_st.connected {
        let who = sync_st
            .user
            .as_ref()
            .map(|u| {
                if !u.email.is_empty() {
                    u.email.as_str()
                } else {
                    u.name.as_str()
                }
            })
            .filter(|s| !s.is_empty())
            .unwrap_or("conta YiMusic");
        format!("Conectado como {who}")
    } else {
        "Conta Google (OAuth)".to_owned()
    };
    rsx! {
        section { class: "st-card glass-panel",
            h2 { class: "st-card-title", Icon { svg: icons::CLOUD, size: 16 } "Sincronização em Nuvem (PostgreSQL)" }
            form {
                class: "sp-form",
                onsubmit: move |e| {
                    e.prevent_default();
                    let url = sync_url();
                    sync_busy.set(true);
                    spawn(async move {
                        match bridge::invoke::<_, SyncStatus>("sync_set_url", &json!({ "url": url })).await {
                            Ok(st) => {
                                sync_url.set(st.server_url.clone());
                                session.cloud_sync.set(st);
                                toasts.show("Servidor de sincronização salvo.", Kind::Success);
                            }
                            Err(err) => toasts.show(&err.message, Kind::Error),
                        }
                        sync_busy.set(false);
                    });
                },
                div { class: "st-row",
                    div { class: "st-row-text",
                        strong { "URL da API de sincronização" }
                        span { "Endereço HTTPS do seu sync-server conectado ao PostgreSQL 18 (ex.: https://sync.seudominio.com)." }
                    }
                    div { class: "st-row-control st-inline",
                        input {
                            r#type: "url",
                            value: "{sync_url}",
                            placeholder: "https://...",
                            disabled: sync_busy(),
                            "aria-label": "URL da API de sincronização",
                            class: "st-url-input",
                            oninput: move |e| sync_url.set(e.value()),
                        }
                        button { r#type: "submit", class: "btn btn--secondary am-btn", disabled: sync_busy(), "Salvar" }
                    }
                }
            }
            div { class: "st-row",
                div { class: "st-row-text",
                    strong { "{sync_who}" }
                    span {
                        if sync_st.connected {
                            "Sincronização automática ativa (tema, curtidas, playlists e histórico)."
                        } else {
                            "Entre com a mesma conta do site para sincronizar entre web, Electron e Rust."
                        }
                    }
                    // SYN-4: erro da última tentativa e mudanças ainda não enviadas.
                    if sync_st.connected {
                        if let Some(err) = sync_st.last_error.as_ref() {
                            span { class: "st-sync-error", role: "status", "Última tentativa falhou: {err}" }
                        } else if sync_st.pending_changes > 0 {
                            span { role: "status", "Há alterações aguardando envio." }
                        }
                    }
                }
                div { class: "st-row-control st-actions",
                    if sync_st.connected {
                        button {
                            r#type: "button",
                            class: "btn btn--secondary am-btn",
                            disabled: sync_busy(),
                            onclick: move |_| {
                                sync_busy.set(true);
                                spawn(async move {
                                    match session.sync_cloud_now().await {
                                        Ok(()) => toasts.show("Biblioteca sincronizada com o PostgreSQL.", Kind::Success),
                                        Err(msg) => toasts.show(&msg, Kind::Error),
                                    }
                                    sync_busy.set(false);
                                });
                            },
                            Icon { svg: icons::REFRESH_CW, size: 14, class: if sync_busy() { "animate-spin" } else { "" } }
                            span { "Sincronizar agora" }
                        }
                        button {
                            r#type: "button",
                            class: "btn btn--secondary am-btn",
                            disabled: sync_busy(),
                            onclick: move |_| {
                                sync_busy.set(true);
                                spawn(async move {
                                    match bridge::invoke0::<SyncStatus>("sync_logout_all").await {
                                        Ok(st) => {
                                            session.cloud_sync.set(st);
                                            toasts.show("Sessão encerrada em todos os aparelhos.", Kind::Success);
                                        }
                                        Err(err) => toasts.show(
                                            format!("Não foi possível sair de todos os aparelhos: {}", err.message),
                                            Kind::Error,
                                        ),
                                    }
                                    sync_busy.set(false);
                                });
                            },
                            Icon { svg: icons::LOG_OUT, size: 14 }
                            span { "Sair de todos" }
                        }
                        button {
                            r#type: "button",
                            class: "btn btn--secondary am-btn",
                            disabled: sync_busy(),
                            onclick: move |_| {
                                sync_busy.set(true);
                                spawn(async move {
                                    match bridge::invoke0::<SyncStatus>("sync_logout").await {
                                        Ok(st) => {
                                            session.cloud_sync.set(st);
                                            toasts.show("Sincronização em nuvem desconectada.", Kind::Info);
                                        }
                                        Err(err) => toasts.show(
                                            format!("Não foi possível desconectar a sincronização: {}", err.message),
                                            Kind::Error,
                                        ),
                                    }
                                    sync_busy.set(false);
                                });
                            },
                            Icon { svg: icons::LOG_OUT, size: 14 }
                            span { "Desconectar" }
                        }
                    } else {
                        div { class: "st-login-form",
                            input {
                                r#type: "email",
                                value: "{sync_email}",
                                placeholder: "E-mail",
                                disabled: sync_busy(),
                                "aria-label": "E-mail da conta",
                                oninput: move |e| sync_email.set(e.value()),
                            }
                            input {
                                r#type: "password",
                                value: "{sync_password}",
                                placeholder: "Senha",
                                disabled: sync_busy(),
                                "aria-label": "Senha da conta",
                                oninput: move |e| sync_password.set(e.value()),
                            }
                            input {
                                r#type: "text",
                                value: "{sync_name}",
                                placeholder: "Nome (só ao criar conta)",
                                disabled: sync_busy(),
                                "aria-label": "Nome da conta",
                                oninput: move |e| sync_name.set(e.value()),
                            }
                            div { class: "st-actions",
                                button {
                                    r#type: "button",
                                    class: "btn btn--secondary am-btn",
                                    disabled: sync_busy(),
                                    onclick: move |_| {
                                        let email = sync_email();
                                        let password = sync_password();
                                        sync_busy.set(true);
                                        spawn(async move {
                                            match bridge::invoke::<_, SyncStatus>("sync_login_password", &json!({ "email": email, "password": password })).await {
                                                Ok(st) => {
                                                    session.cloud_sync.set(st);
                                                    sync_password.set(String::new());
                                                    let result = session.sync_cloud_now().await;
                                                    let (msg, kind) = post_login_sync_toast("Conta conectada", &result);
                                                    toasts.show(msg, kind);
                                                }
                                                Err(err) => toasts.show(&err.message, Kind::Error),
                                            }
                                            sync_busy.set(false);
                                        });
                                    },
                                    span { "Entrar" }
                                }
                                button {
                                    r#type: "button",
                                    class: "btn btn--secondary am-btn",
                                    disabled: sync_busy(),
                                    onclick: move |_| {
                                        let email = sync_email();
                                        let password = sync_password();
                                        let name = sync_name();
                                        sync_busy.set(true);
                                        spawn(async move {
                                            match bridge::invoke::<_, SyncStatus>("sync_register", &json!({ "email": email, "password": password, "name": name })).await {
                                                Ok(st) => {
                                                    session.cloud_sync.set(st);
                                                    sync_password.set(String::new());
                                                    let result = session.sync_cloud_now().await;
                                                    let (msg, kind) = post_login_sync_toast("Conta criada", &result);
                                                    toasts.show(msg, kind);
                                                }
                                                Err(err) => toasts.show(&err.message, Kind::Error),
                                            }
                                            sync_busy.set(false);
                                        });
                                    },
                                    span { "Criar conta" }
                                }
                                button {
                                    r#type: "button",
                                    class: "btn btn--secondary am-btn",
                                    disabled: sync_busy() || sync_st.server_url.is_empty(),
                                    onclick: move |_| {
                                        sync_busy.set(true);
                                        spawn(async move {
                                            match bridge::invoke0::<SyncStatus>("sync_login_google").await {
                                                Ok(st) => {
                                                    session.cloud_sync.set(st);
                                                    let result = session.sync_cloud_now().await;
                                                    let (msg, kind) = post_login_sync_toast("Conta Google vinculada", &result);
                                                    toasts.show(msg, kind);
                                                }
                                                Err(err) => toasts.show(&err.message, Kind::Error),
                                            }
                                            sync_busy.set(false);
                                        });
                                    },
                                    span { "Conectar com Google" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SettingsView() -> Element {
    let mut player = use_context::<Player>();
    let connected = *player.connected.read();
    let account_desc = use_context::<Session>()
        .account
        .read()
        .as_ref()
        .map_or_else(
            || "Opcional. Libera busca, biblioteca, playlists e downloads da sua conta.".to_owned(),
            |a| format!("Conectado como {}.", a.name),
        );
    let auto_radio = *player.auto_radio.read();
    let normalize = *player.normalize.read();
    let compressor = *player.compressor.read();
    let spin = *player.cover_spin.read();
    let mut nav = use_context::<Nav>();
    let gapless = *player.gapless.read();
    let skip_silence = *player.skip_silence.read();
    let keep_pitch = *player.keep_pitch.read();
    let history_paused = !*player.history_enabled.read();
    let dl = use_context::<crate::downloads::Downloads>();
    let desktop = use_context::<crate::desktop::Desktop>();
    let dp = *desktop.prefs.read();
    let login_supported = *desktop.login_supported.read();
    let mut version = use_signal(String::new);
    use_hook(move || {
        desktop.refresh_login_item();
        spawn(async move {
            if let Ok(v) = crate::bridge::invoke0::<String>("app_get_version").await {
                version.set(v);
            }
        });
    });
    let quota = *dl.quota_gb.read();
    rsx! {
        div { class: "settings-view",
            div { class: "section-header",
                div {
                    h1 { class: "section-title", "Ajustes" }
                }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::USER_ROUND, size: 16 } "Conta" }
                Row {
                    title: "YouTube Music",
                    desc: account_desc,
                    button { r#type: "button", class: "btn btn--secondary am-btn", id: "btn-account", onclick: move |_| player.show_account_modal.set(true),
                        if connected { "Gerenciar" } else { "Entrar" }
                    }
                }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::PALETTE, size: 16 } "Aparência" }
                Row { title: "Tema", desc: "Claro, escuro ou seguir o sistema.", ThemeToggle {} }
                Row {
                    title: "Girar o disco",
                    desc: "Em Tocando agora e no Início, o selo do disco gira enquanto a música toca.",
                    Switch { checked: spin, label: "Girar o disco", on_change: move |_| player.toggle_cover_spin() }
                }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::RADIO, size: 16 } "Reprodução" }
                if connected {
                Row {
                    title: "Continuar com músicas parecidas",
                    desc: "Quando a fila acaba (repetição desligada), toca faixas relacionadas à última em vez de parar.",
                    Switch { checked: auto_radio, label: "Continuar com músicas parecidas", on_change: move |v| player.set_auto_radio(v) }
                }
                }
                Row {
                    title: "Saída de áudio",
                    desc: "Onde suas músicas tocam. Se o aparelho desconectar, volta para o padrão do Windows.",
                    DeviceSetting {}
                }
                Row {
                    title: "Sem pausa entre as faixas",
                    desc: "Emenda uma música na outra sem silêncio, como em discos ao vivo.",
                    Switch { checked: gapless, label: "Sem pausa entre as faixas", on_change: move |v| player.set_gapless(v) }
                }
                Row {
                    title: "Crossfade",
                    desc: "Mistura o fim de uma música com o começo da próxima.",
                    CrossfadeSetting {}
                }
                Row {
                    title: "Pular silêncio no fim",
                    desc: "Passa para a próxima assim que a música termina de verdade.",
                    Switch { checked: skip_silence, label: "Pular silêncio no fim", on_change: move |v| player.set_skip_silence(v) }
                }
                Row {
                    title: "Manter o tom ao mudar a velocidade",
                    desc: "Desligado, a voz fica mais aguda ou mais grave junto com a velocidade.",
                    Switch { checked: keep_pitch, label: "Manter o tom ao mudar a velocidade", on_change: move |v| player.set_keep_pitch(v) }
                }
                Row {
                    title: "Normalizar volume",
                    desc: "Deixa todas as músicas com volume parecido.",
                    Switch { checked: normalize, label: "Normalizar volume", on_change: move |v| player.set_normalize(v) }
                }
                Row {
                    title: "Compressor de áudio",
                    desc: "Achata os picos e levanta o volume das partes baixas (útil quando o álbum varia muito de volume).",
                    Switch { checked: compressor, label: "Compressor de áudio", on_change: move |v| player.set_compressor(v) }
                }
                Row {
                    title: "Timer de desligar",
                    desc: "Pausa a música depois de um tempo ou no fim da faixa atual. Some ao fechar o app.",
                    SleepTimerSetting {}
                }
                Row {
                    title: "Pausar histórico de reprodução",
                    desc: "Para de registrar o que você ouve no app (o histórico já salvo é mantido).",
                    Switch { checked: history_paused, label: "Pausar histórico de reprodução", on_change: move |paused: bool| player.set_history_enabled(!paused) }
                }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::MONITOR, size: 16 } "Windows" }
                Row {
                    title: "Progresso na barra de tarefas",
                    desc: "Mostra o andamento da faixa no ícone do YiMusic na barra de tarefas.",
                    Switch { checked: dp.taskbar_progress, label: "Progresso na barra de tarefas", on_change: move |v| desktop.update(|p| p.taskbar_progress = v) }
                }
                if login_supported {
                    Row {
                        title: "Iniciar com o Windows",
                        desc: "Liga o YiMusic sozinho quando o Windows inicia.",
                        Switch { checked: dp.start_with_windows, label: "Iniciar com o Windows", on_change: move |v| desktop.set_login_item(v, dp.start_minimized) }
                    }
                    Row {
                        title: "Iniciar minimizado",
                        desc: "Ao iniciar com o Windows, abre direto minimizado na barra de tarefas.",
                        label { class: "st-switch",
                            input {
                                r#type: "checkbox",
                                checked: dp.start_minimized,
                                disabled: !dp.start_with_windows,
                                "aria-label": "Iniciar minimizado",
                                onchange: move |e| desktop.set_login_item(true, e.checked()),
                            }
                            span { class: "st-switch-track" }
                        }
                    }
                }
                Row {
                    title: "Notificar faixas novas",
                    desc: "Aviso do Windows com o nome da faixa quando a janela não está em foco.",
                    Switch { checked: dp.desktop_notifications, label: "Notificar faixas novas", on_change: move |v| desktop.update(|p| p.desktop_notifications = v) }
                }
            }
            if connected && yimusic_types::containment::YOUTUBE_DOWNLOADS_ENABLED {
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::DOWNLOAD, size: 16 } "Downloads" }
                Row {
                    title: "Limite de espaço (GB)",
                    desc: "Ao passar do limite, as faixas mais antigas são removidas para caber as novas. A faixa tocando offline nunca sai.",
                    select {
                        class: "st-select",
                        "aria-label": "Limite de espaço dos downloads em GB",
                        value: "{quota}",
                        onchange: move |e| {
                            if let Ok(gb) = e.value().parse::<u64>() {
                                dl.set_quota(gb);
                            }
                        },
                        for gb in crate::downloads::QUOTA_OPTIONS {
                            option { key: "{gb}", value: "{gb}", selected: quota == gb, if gb == 0 { "Ilimitado" } else { "{gb} GB" } }
                        }
                    }
                }
            }
            }
            // Telas-4: título de seção como os outros cards (navegação por cabeçalhos).
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::SHIELD_CHECK, size: 16 } "Privacidade" }
                if connected {
                    SecurityPanel {}
                }
                Row {
                    title: "Dados guardados",
                    desc: "Veja e apague a sessão do Google, downloads, histórico, curtidas e playlists.",
                    button { r#type: "button", class: "btn btn--secondary am-btn", id: "btn-stored", onclick: move |_| nav.tab.set(Tab::Stored), "Ver dados" }
                }
            }
            if CLOUD_SYNC_UI {
                CloudSyncCard {}
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::INFO, size: 16 } "Sobre" }
                div { class: "st-row",
                    div { class: "st-row-text",
                        strong { if version().is_empty() { "YiMusic" } else { "YiMusic v{version}" } }
                        span { "Player de música para Windows • por Jubo" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_login_toast_only_reports_success_after_sync() {
        let (msg, kind) = post_login_sync_toast("Conta conectada", &Ok(()));
        assert_eq!(msg, "Conta conectada e sincronizada.");
        assert!(matches!(kind, Kind::Success));

        let (msg, kind) = post_login_sync_toast("Conta conectada", &Err("HTTP 500".into()));
        assert!(msg.contains("sincronização falhou"));
        assert!(msg.contains("HTTP 500"));
        assert!(matches!(kind, Kind::Error));
    }
}
