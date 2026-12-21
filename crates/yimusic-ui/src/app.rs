use dioxus::prelude::*;
use serde_json::Value;
use wasm_bindgen::JsCast;
use yimusic_types::{events, PlaylistData};

use crate::bridge;
use crate::cache::use_ytm;
use crate::components::account_modal::AccountModal;
use crate::components::close_confirm::CloseConfirm;
use crate::components::equalizer::EqualizerModal;
use crate::components::header::{Header, HeaderAccount};
use crate::components::lock_screen::LockScreen;
use crate::components::login::GoogleLoginScreen;
use crate::components::lyrics_modal::LyricsModal;
use crate::components::miniplayer::MiniPlayer;
use crate::components::nowplaying::NowPlaying;
use crate::components::playerbar::PlayerBar;
use crate::components::queue_drawer::QueueDrawer;
use crate::components::shortcuts::ShortcutsModal;
use crate::components::sidebar::Sidebar;
use crate::components::titlebar::TitleBar;
use crate::components::trackmenu::{TrackMenuCtx, TrackMenuHost};
use crate::components::visualizer::VisualizerOverlay;
use crate::dom;
use crate::session::Session;
use crate::state::{Nav, Player, Tab};
use crate::theme;
use crate::toast::{ToastHost, Toasts};
use crate::userdata::UserData;
use crate::views::ActiveView;

fn is_interactive_shortcut_target(tag: &str, role: &str) -> bool {
    // C-07/UX-01: Space em link/aba/opção/chave pertence ao elemento, não ao
    // atalho global de play/pause (ex.: `ArtistLink` é `role="link"`).
    const ROLES: [&str; 8] = [
        "button", "menuitem", "link", "tab", "option", "switch", "checkbox", "slider",
    ];
    matches!(
        tag.to_ascii_lowercase().as_str(),
        "button" | "a" | "input" | "select" | "summary"
    ) || ROLES.iter().any(|r| role.eq_ignore_ascii_case(r))
}

fn install_shortcuts(mut player: Player, mut nav: Nav, session: Session) {
    dom::on_window_keydown(move |e| {
        let target = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        if let Some(t) = &target {
            if dom::is_text_field(t) {
                return;
            }
        }
        // Espaço/Enter num botão focado são ativados pelo próprio botão (clique
        // nativo), mas a troca continua vindo do teclado. Marca a janela antes
        // do clique disparar, inclusive na repetição do Enter, para play/pause
        // e miniplayer trocarem sem animação.
        if matches!(e.code().as_str(), "Space" | "Enter") {
            dom::flash_keyboard_input();
        }
        if e.repeat() || !session.valid() || session.locked() {
            return;
        }
        if let Some(t) = &target {
            let role = t.get_attribute("role").unwrap_or_default();
            if is_interactive_shortcut_target(&t.tag_name(), &role)
                || t.closest("button, a, select, summary, [role='button'], [role='menuitem'], [role='link'], [role='tab'], [role='option'], [role='switch'], [role='checkbox']")
                    .ok()
                    .flatten()
                    .is_some()
            {
                return;
            }
            if t.closest("[data-no-media-keys]").ok().flatten().is_some() {
                return;
            }
        }
        let plain = !e.ctrl_key() && !e.alt_key() && !e.meta_key();
        match e.code().as_str() {
            "Space" => {
                e.prevent_default();
                player.toggle_play();
            }
            "KeyM" if plain => {
                e.prevent_default();
                player.toggle_mute();
            }
            "ArrowUp" | "ArrowDown" if e.ctrl_key() && !e.meta_key() && !e.alt_key() => {
                if dom::slider_or_field_focused() {
                    return;
                }
                e.prevent_default();
                let step = if e.code() == "ArrowUp" { 0.05 } else { -0.05 };
                let v = *player.volume.peek();
                player.change_volume(v + step);
            }
            "ArrowLeft" | "ArrowRight" if plain => {
                if dom::slider_or_field_focused() {
                    return;
                }
                e.prevent_default();
                if e.code() == "ArrowLeft" {
                    player.prev_track();
                } else {
                    player.next_track(false);
                }
            }
            _ if e.key() == "?" && plain => {
                e.prevent_default();
                nav.show_shortcuts.set(true);
            }
            _ => {}
        }
    });

    // O clique nativo do Espaço em botão focado dispara no keyup; renovar a
    // janela cobre esse caminho sem animar a troca.
    dom::on_window_keyup(|e| {
        if e.code().as_str() == "Space" {
            dom::flash_keyboard_input();
        }
    });
}

#[component]
fn LikesSync() -> Element {
    let data = use_context::<UserData>();
    let q = use_ytm::<PlaylistData>(Some("liked".into()), "ytm_liked", serde_json::json!({}));
    let loaded = q.data.clone();
    let failed = q.error.is_some();
    use_effect(use_reactive!(|(loaded, failed)| {
        if let Some(d) = loaded {
            data.merge_account_likes(&d.tracks, d.complete);
        } else if failed {
            data.likes_settled();
        }
    }));
    rsx! {}
}

#[component]
pub fn App() -> Element {
    let theme_ctx = use_context_provider(theme::new_ctx);
    let toasts = use_context_provider(Toasts::new);
    let mut data = use_context_provider(|| UserData::new(toasts));
    let player = use_context_provider(|| Player::new(data, toasts));
    let menu = use_context_provider(TrackMenuCtx::new);
    let nav = use_context_provider(|| Nav {
        tab: Signal::new(Tab::Home),
        mood: Signal::new("all".to_owned()),
        search: Signal::new(String::new()),
        sidebar_collapsed: Signal::new(
            web_sys::window()
                .and_then(|w| w.match_media("(max-width: 900px)").ok().flatten())
                .is_some_and(|m| m.matches()),
        ),
        show_shortcuts: Signal::new(false),
        playlist: Signal::new(None),
        playlist_highlight: Signal::new(None),
        artist: Signal::new(None),
        artist_return: Signal::new(None),
    });
    let session = use_context_provider(|| Session::new(player, data, nav, menu, theme_ctx, toasts));
    let downloads = use_context_provider(|| crate::downloads::Downloads::new(toasts));
    let desktop = use_context_provider(crate::desktop::Desktop::new);
    let mut close_prompt = desktop.show_close_prompt;
    let mut maximized = use_signal(|| false);

    use_effect(move || {
        if *data.reconnect.read() {
            data.reconnect.set(false);
            session.disconnect();
        }
    });

    use_hook(move || {
        install_shortcuts(player, nav, session);
        player.install();
        spawn(async move {
            if let Ok(Value::Object(state)) = bridge::invoke0::<Value>("store_get_all").await {
                theme::load_from_store(theme_ctx, &state);
                data.load(&state);
                player.load(&state);
                player.load_lyrics_prefs(&state);
                downloads.load(&state);
                desktop.load(&state);
                session.load(&state);
            }
            session.install();
            downloads.install();
            if let Ok(m) = bridge::invoke0::<bool>("window_is_maximized").await {
                maximized.set(m);
            }
            let _ =
                bridge::listen_forever(events::WINDOW_MAXIMIZED, move |m: bool| maximized.set(m))
                    .await;
            let _ = bridge::listen_forever(events::CLOSE_REQUESTED, move |_: ()| {
                close_prompt.set(true)
            })
            .await;
            let _ = bridge::invoke0::<()>("app_ready").await;
        });
    });

    let tab = *nav.tab.read();
    let view_key = format!(
        "{tab:?}:{}:{}",
        nav.playlist.read().as_ref().map_or("", |p| p.id.as_str()),
        nav.artist.read().as_ref().map_or("", |a| a.id.as_str())
    );
    use_effect(move || {
        let _ = nav.tab.read();
        let _ = nav.playlist.read();
        let _ = nav.artist.read();
        if let Some(el) = dom::element_by_id("main-scroll-area") {
            el.set_scroll_top(0);
        }
    });

    if !*session.ready.read() {
        return rsx! {
            div { class: "app-container", "aria-busy": "true" }
        };
    }
    let locked = session.locked();
    let account_valid = session.valid();
    if !account_valid {
        return rsx! {
            div { class: "app-container login-mode", inert: locked.then_some("true"),
                div { class: "ambient-background",
                    div { class: "ambient-glow glow-1" }
                    div { class: "ambient-glow glow-2" }
                }
                TitleBar { is_login: true, maximized }
                GoogleLoginScreen {}
                ToastHost {}
            }
            if locked {
                LockScreen {}
            }
            if close_prompt() {
                CloseConfirm {}
            }
        };
    }
    let header_account = session.account.read().as_ref().map(|a| HeaderAccount {
        connected: true,
        name: a.name.clone(),
        avatar: a.avatar.clone(),
        premium: a.is_premium == Some(true),
    });
    let likes_on = *player.account_ok.read();

    let track = player.current.read();
    // Só as cores extraídas da capa vão inline; sem elas valem os padrões
    // de `.app-container` em views.css.
    let mut theme_vars = String::new();
    if !track.color.is_empty() {
        theme_vars.push_str(&format!("--theme-ambient: {};", track.color));
    }
    if !track.secondary_color.is_empty() {
        theme_vars.push_str(&format!("--theme-secondary: {};", track.secondary_color));
    }
    let mini = *player.mini.read();
    let container_class = if mini {
        "app-container mini-mode mini-window-mode"
    } else {
        "app-container"
    };
    let track_key = format!("{}|{}|{}", track.id, track.cover, *player.account_ok.read());
    use_effect(use_reactive!(|track_key| {
        let _ = track_key;
        player.track_changed();
    }));

    rsx! {
        div { class: "{container_class}", style: "{theme_vars}", inert: locked.then_some("true"),
            a {
                class: "skip-link",
                href: "#main-scroll-area",
                onclick: move |e| {
                    e.prevent_default();
                    if let Some(el) = dom::element_by_id("main-scroll-area") {
                        let _ = el.focus();
                        el.scroll_into_view();
                    }
                },
                "Pular para o conteúdo"
            }
            div { class: "ambient-background",
                div { class: "ambient-glow glow-1" }
                div { class: "ambient-glow glow-2" }
            }
            TitleBar { maximized }
            div { class: "app-workspace",
                Sidebar {}
                div { class: "main-scroll-area custom-scrollbar", id: "main-scroll-area", tabindex: "-1",
                    Header { show_moods: tab == Tab::Home, account: header_account }
                    main { class: "content-container",
                        div { key: "{view_key}", class: "tab-transition",
                            ActiveView { tab }
                        }
                    }
                }
            }
            PlayerBar {}
            if likes_on {
                LikesSync {}
            }
            crate::downloads::DownloadsSync { locked }
            crate::desktop::DesktopSync {}
            TrackMenuHost {}
            ToastHost {}
            if !mini {
                if *player.show_lyrics.read() {
                    LyricsModal {}
                }
                if *player.show_now_playing.read() {
                    NowPlaying {}
                }
                if *player.show_equalizer.read() {
                    EqualizerModal {}
                }
                if *player.show_visualizer.read() {
                    VisualizerOverlay {}
                }
                if *player.show_queue.read() {
                    QueueDrawer {}
                }
            } else {
                MiniPlayer {}
            }
            if *nav.show_shortcuts.read() {
                ShortcutsModal {}
            }
            if *player.show_account_modal.read() && !mini {
                AccountModal {}
            }
        }
        if locked {
            LockScreen {}
        }
        if close_prompt() {
            CloseConfirm {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_shortcut_ignores_interactive_targets() {
        assert!(is_interactive_shortcut_target("BUTTON", ""));
        assert!(is_interactive_shortcut_target("button", ""));
        assert!(is_interactive_shortcut_target("A", ""));
        assert!(is_interactive_shortcut_target("DIV", "button"));
        assert!(is_interactive_shortcut_target("DIV", "MENUITEM"));
        assert!(!is_interactive_shortcut_target("DIV", ""));
        // C-07: `ArtistLink` (span role=link) e abas não disparam play/pause.
        assert!(is_interactive_shortcut_target("SPAN", "link"));
        assert!(is_interactive_shortcut_target("DIV", "tab"));
        assert!(is_interactive_shortcut_target("SELECT", ""));
        assert!(!is_interactive_shortcut_target("BODY", "presentation"));
    }
}
