use dioxus::prelude::*;

use crate::components::security_panel::SecurityPanel;
use crate::components::shared::ThemeToggle;
use crate::eq::SleepTimer;
use crate::icons::{self, Icon};
use crate::state::Player;

#[component]
fn Row(title: &'static str, desc: &'static str, children: Element) -> Element {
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

#[component]
fn SleepTimerSetting() -> Element {
    let player = use_context::<Player>();
    let mut tick = use_signal(|| 0u32);
    let timer = *player.sleep_timer.read();
    let _ = tick();
    use_effect(use_reactive!(|timer| {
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

#[component]
pub fn SettingsView() -> Element {
    let mut player = use_context::<Player>();
    let auto_radio = *player.auto_radio.read();
    let normalize = *player.normalize.read();
    let compressor = *player.compressor.read();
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
        div { class: "settings-view animate-fade-in",
            div { class: "section-header",
                div {
                    span { class: "section-subtitle", "PREFERÊNCIAS DO APP" }
                    h1 { class: "section-title", "Configurações" }
                }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::PALETTE, size: 16 } "Aparência" }
                Row { title: "Tema", desc: "Claro, escuro ou seguir o sistema.", ThemeToggle {} }
            }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::RADIO, size: 16 } "Reprodução" }
                Row {
                    title: "Continuar com músicas parecidas",
                    desc: "Quando a fila acaba (repetição desligada), toca faixas relacionadas à última em vez de parar.",
                    Switch { checked: auto_radio, label: "Continuar com músicas parecidas", on_change: move |v| player.set_auto_radio(v) }
                }
                Row {
                    title: "Normalizar volume",
                    desc: "Abaixa as faixas gravadas mais altas para todas soarem parecidas (alvo de -14 LKFS). Não aumenta as baixas.",
                    Switch { checked: normalize, label: "Normalizar volume", on_change: move |v| player.set_normalize(v) }
                }
                Row {
                    title: "Compressor de áudio",
                    desc: "Achata os picos e levanta o volume das partes baixas (útil quando o álbum varia muito de volume).",
                    Switch { checked: compressor, label: "Compressor de áudio", on_change: move |v| player.set_compressor(v) }
                }
                Row {
                    title: "Timer de desligar",
                    desc: "Pausa a música depois de um tempo ou no fim da faixa atual. Desligado por padrão e some ao fechar o app.",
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
                    title: "Fechar para a bandeja",
                    desc: "O X esconde a janela e a música continua. Para sair, use o ícone do YiMusic perto do relógio.",
                    Switch { checked: dp.close_to_tray, label: "Fechar para a bandeja", on_change: move |v| desktop.update(|p| p.close_to_tray = v) }
                }
                Row {
                    title: "Progresso na barra de tarefas",
                    desc: "Mostra o andamento da faixa no ícone do YiMusic na barra de tarefas.",
                    Switch { checked: dp.taskbar_progress, label: "Progresso na barra de tarefas", on_change: move |v| desktop.update(|p| p.taskbar_progress = v) }
                }
                if login_supported {
                    Row {
                        title: "Iniciar com o Windows",
                        desc: "Liga o YiMusic sozinho quando o Windows inicia (registro do Windows).",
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
                    desc: "Aviso do Windows com o nome da faixa quando a janela não está em foco. Desligado por padrão.",
                    Switch { checked: dp.desktop_notifications, label: "Notificar faixas novas", on_change: move |v| desktop.update(|p| p.desktop_notifications = v) }
                }
            }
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
            section { class: "st-card glass-panel", SecurityPanel {} }
            section { class: "st-card glass-panel",
                h2 { class: "st-card-title", Icon { svg: icons::INFO, size: 16 } "Sobre" }
                div { class: "st-row",
                    div { class: "st-row-text",
                        strong { if version().is_empty() { "YiMusic Pro" } else { "YiMusic Pro v{version}" } }
                        span { "Player desktop para YouTube Music • por Junior" }
                    }
                }
            }
        }
    }
}
