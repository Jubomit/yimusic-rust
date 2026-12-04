use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use yimusic_types::store_keys;

use crate::bridge;
use crate::state::Player;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub close_to_tray: bool,
    pub ask_on_close: bool,
    pub taskbar_progress: bool,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub desktop_notifications: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            close_to_tray: false,
            ask_on_close: true,
            taskbar_progress: true,
            start_with_windows: false,
            start_minimized: false,
            desktop_notifications: false,
        }
    }
}

fn prefs_json(p: Prefs) -> Value {
    json!({
        "closeToTray": p.close_to_tray,
        "askOnClose": p.ask_on_close,
        "taskbarProgress": p.taskbar_progress,
        "desktopNotifications": p.desktop_notifications,
    })
}

#[derive(Deserialize)]
struct LoginItem {
    supported: bool,
    enabled: bool,
    minimized: bool,
}

#[derive(Clone, Copy)]
pub struct Desktop {
    pub prefs: Signal<Prefs>,
    pub login_supported: Signal<bool>,
    pub show_close_prompt: Signal<bool>,
}

impl Desktop {
    pub fn new() -> Self {
        Self {
            prefs: Signal::new(Prefs::default()),
            login_supported: Signal::new(true),
            show_close_prompt: Signal::new(false),
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        if let Some(p) = state
            .get(store_keys::DESKTOP_PREFS)
            .and_then(|v| serde_json::from_value::<Prefs>(v.clone()).ok())
        {
            self.prefs.set(p);
        }
        self.push();
    }

    fn push(self) {
        let p = *self.prefs.peek();
        spawn_forever(async move {
            let _ = bridge::invoke::<_, ()>("desktop_prefs", &prefs_json(p)).await;
        });
    }

    /// Grava a escolha do aviso antes de fechar ou esconder a janela.
    pub async fn remember_close(mut self, to_tray: bool) {
        let mut p = *self.prefs.peek();
        p.ask_on_close = false;
        p.close_to_tray = to_tray;
        self.prefs.set(p);
        let _ = bridge::invoke::<_, ()>("desktop_prefs", &prefs_json(p)).await;
        let _ = bridge::invoke::<_, ()>(
            "store_set",
            &json!({ "key": store_keys::DESKTOP_PREFS, "value": p }),
        )
        .await;
    }

    fn save(mut self, p: Prefs) {
        self.prefs.set(p);
        spawn_forever(async move {
            let _ = bridge::invoke::<_, ()>(
                "store_set",
                &json!({ "key": store_keys::DESKTOP_PREFS, "value": p }),
            )
            .await;
        });
        self.push();
    }

    pub fn update(self, f: impl FnOnce(&mut Prefs)) {
        let mut p = *self.prefs.peek();
        f(&mut p);
        self.save(p);
    }

    fn mirror(self, s: LoginItem) {
        let mut sup = self.login_supported;
        sup.set(s.supported);
        if s.supported {
            self.update(|p| {
                p.start_with_windows = s.enabled;
                p.start_minimized = s.enabled && s.minimized;
            });
        }
    }

    pub fn refresh_login_item(self) {
        spawn(async move {
            if let Ok(s) = bridge::invoke0::<LoginItem>("desktop_get_login_item").await {
                self.mirror(s);
            }
        });
    }

    pub fn set_login_item(self, enabled: bool, minimized: bool) {
        spawn(async move {
            if let Ok(s) = bridge::invoke::<_, LoginItem>(
                "desktop_set_login_item",
                &json!({ "enabled": enabled, "minimized": minimized }),
            )
            .await
            {
                self.mirror(s);
            }
        });
    }
}

#[component]
pub fn DesktopSync() -> Element {
    let player = use_context::<Player>();
    let mut tick = use_signal(|| 0u64);
    let mut notified = use_signal(String::new);
    let t = player.current.read().clone();
    let playing = *player.playing.read();
    let duration = *player.duration.read();
    let account_ok = *player.account_ok.read();
    let n = tick();
    let (id, title, artist) = (t.id.clone(), t.title.clone(), t.artist.clone());
    let id2 = id.clone();
    use_effect(use_reactive!(|(
        id,
        title,
        artist,
        playing,
        duration,
        account_ok,
        n,
    )| {
        let _ = n;
        let time = *player.current_time.peek();
        let dur = if duration > 0.0 {
            duration
        } else {
            player.current.peek().duration
        };
        let progress = if !id.is_empty() && dur > 0.0 {
            (time / dur).min(1.0)
        } else {
            -1.0
        };
        let has = !id.is_empty() && account_ok;
        spawn(async move {
            let _ = bridge::invoke::<_, ()>(
                "desktop_playback",
                &json!({ "playing": playing, "hasTrack": has, "title": if has { title } else { String::new() }, "artist": if has { artist } else { String::new() }, "progress": progress }),
            )
            .await;
            if playing {
                crate::dom::sleep_ms(1000).await;
                if *player.playing.peek() && tick() == n {
                    tick += 1;
                }
            }
        });
    }));
    let restored = player.is_restored_current();
    let cur = t.clone();
    let id = id2;
    use_effect(use_reactive!(|(id, restored)| {
        if id.is_empty() || *notified.peek() == id {
            return;
        }
        notified.set(id.clone());
        if restored {
            return;
        }
        let c = cur.clone();
        spawn(async move {
            let _ = bridge::invoke::<_, bool>(
                "desktop_notify_track",
                &json!({ "title": c.title, "artist": c.artist }),
            )
            .await;
        });
    }));
    rsx! {}
}
