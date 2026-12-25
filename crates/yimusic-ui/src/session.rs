use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use yimusic_types::{
    containment, events, is_local_id, store_keys, Account, AccountStatus, StoreSetArgs,
    SyncOutcome, SyncStatus,
};

use crate::bridge;
use crate::cache;
use crate::state::{Nav, Player, SessionCheck, Tab};
use crate::theme::{self, ThemeCtx};
use crate::toast::{Kind, Toasts};
use crate::userdata::UserData;

const RECHECK_MS: i32 = 10 * 60 * 1000;
const RETRY_MS: i32 = 60 * 1000;
const HOLD_MS: i32 = 20 * 1000;

fn keeps_session(status: &AccountStatus) -> bool {
    status.is_connected || !matches!(status.reason.as_str(), "no-session" | "vault-unreadable")
}

pub fn is_account_valid(a: &Account) -> bool {
    a.is_connected
        && (a.email.is_empty()
            || (a.email.contains('@') && a.email.contains('.') && a.email.len() >= 5))
}

fn account_key(a: &Account) -> String {
    let channel = a.channel_id.trim();
    if channel.is_empty() {
        a.email.trim().to_lowercase()
    } else {
        channel.to_owned()
    }
}

fn is_account_switch(prev: Option<&Account>, next: &Account) -> bool {
    prev.is_some_and(|p| account_key(p) != account_key(next))
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct StoredAccount {
    is_connected: bool,
    name: String,
    email: String,
    avatar: String,
    is_premium: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub lyrics_external: bool,
}

#[derive(Clone, Copy)]
pub struct Session {
    pub account: Signal<Option<Account>>,
    pub notice: Signal<String>,
    pub syncing: Signal<bool>,
    pub ready: Signal<bool>,
    pub prefs: Signal<Prefs>,
    pub last_sync: Signal<String>,
    pub cloud_sync: Signal<SyncStatus>,
    epoch: Signal<u32>,
    kept: Signal<bool>,
    player: Player,
    data: UserData,
    nav: Nav,
    theme: ThemeCtx,
    toasts: Toasts,
}

fn persist_account(a: &Account) {
    let stored = StoredAccount {
        is_connected: true,
        name: a.name.clone(),
        email: a.email.clone(),
        avatar: a.avatar.clone(),
        is_premium: a.is_premium,
    };
    let value = serde_json::to_value(stored).unwrap_or(Value::Null);
    spawn_forever(async move {
        let _ = bridge::invoke::<_, ()>(
            "store_set",
            &StoreSetArgs {
                key: store_keys::ACCOUNT.into(),
                value,
            },
        )
        .await;
    });
}

impl Session {
    pub fn new(player: Player, data: UserData, nav: Nav, theme: ThemeCtx, toasts: Toasts) -> Self {
        Self {
            account: Signal::new(None),
            notice: Signal::new(String::new()),
            syncing: Signal::new(false),
            ready: Signal::new(false),
            prefs: Signal::new(Prefs::default()),
            last_sync: Signal::new("Agora mesmo".into()),
            cloud_sync: Signal::new(SyncStatus::default()),
            epoch: Signal::new(0),
            kept: Signal::new(false),
            player,
            data,
            nav,
            theme,
            toasts,
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        let stored = state
            .get(store_keys::ACCOUNT)
            .and_then(|v| serde_json::from_value::<StoredAccount>(v.clone()).ok());
        if let Some(s) = stored.filter(|s| s.is_connected) {
            let acc = Account {
                is_connected: true,
                name: if s.name.trim().is_empty() {
                    "Usuário".into()
                } else {
                    s.name
                },
                email: s.email,
                avatar: s.avatar,
                is_premium: s.is_premium,
                ..Account::default()
            };
            if is_account_valid(&acc) {
                self.account.set(Some(acc));
                cache::hold();
                self.apply_connected();
            }
        }
    }

    fn apply_connected(&self) {
        let mut connected = self.player.connected;
        let valid = self.account.peek().as_ref().is_some_and(is_account_valid);
        if *connected.peek() != valid {
            connected.set(valid);
        }
    }

    fn drop_account_playback(&self) {
        let mut player = self.player;
        let foreign = |id: &str| !id.is_empty() && !is_local_id(id);
        let mixed = foreign(&player.current.peek().id)
            || player.queue.peek().iter().any(|t| foreign(&t.id));
        if mixed {
            player.reset_playback();
        }
        player
            .lyric_offsets
            .write()
            .retain(|(id, _)| is_local_id(id));
    }

    fn set_check(self, next: SessionCheck) {
        let mut check = self.player.check;
        if *check.peek() != next {
            check.set(next);
        }
    }

    fn confirm(self, acc: Account) {
        let previous = *self.player.check.peek();
        if self.adopt(acc) {
            if previous == SessionCheck::Expired {
                cache::invalidate_all();
            }
            self.set_check(previous.verified());
        }
    }

    fn on_player_account(self, recognized: bool) {
        if recognized {
            if *self.player.check.peek() == SessionCheck::Refused {
                self.set_check(SessionCheck::Confirmed);
            }
            return;
        }
        if self.account.peek().is_none() {
            return;
        }
        self.set_check(SessionCheck::Refused);
        let mut modal = self.player.show_account_modal;
        self.toasts.show_action(
            "O YouTube Music não reconheceu sua conta, e podem tocar anúncios. Entre de novo.",
            Kind::Error,
            "Entrar",
            move || modal.set(true),
        );
    }

    pub fn connect(self, acc: Account) -> bool {
        if !self.adopt(acc) {
            return false;
        }
        cache::invalidate_all();
        cache::release();
        true
    }

    fn adopt(mut self, acc: Account) -> bool {
        if !is_account_valid(&acc) {
            return false;
        }
        let acc = Account {
            name: if acc.name.trim().is_empty() {
                "Usuário".into()
            } else {
                acc.name
            },
            ..acc
        };
        if is_account_switch(self.account.peek().as_ref(), &acc) {
            self.drop_account_playback();
            self.data.leave_account(true);
            cache::invalidate_all();
            let mut nav = self.nav;
            nav.tab.set(Tab::Home);
            nav.mood.set("all".into());
            nav.search.set(String::new());
            nav.playlist.set(None);
            nav.artist.set(None);
            nav.artist_return.set(None);
        }
        persist_account(&acc);
        self.account.set(Some(acc));
        self.set_check(SessionCheck::Confirmed);
        self.notice.set(String::new());
        self.apply_connected();
        true
    }

    pub fn disconnect(self) {
        self.drop_account_playback();
        self.data.leave_account(false);
        self.suspend();
    }

    pub fn suspend(mut self) {
        *self.epoch.write() += 1;
        self.player.hold_online();
        self.account.set(None);
        self.set_check(SessionCheck::Pending);
        let mut player = self.player;
        player.show_account_modal.set(false);
        self.apply_connected();
        cache::invalidate_all();
        let mut nav = self.nav;
        nav.tab.set(Tab::Home);
        nav.mood.set("all".into());
        nav.search.set(String::new());
        nav.playlist.set(None);
        nav.artist.set(None);
        nav.artist_return.set(None);
        self.cloud_sync.set(SyncStatus::default());
        self.last_sync.set(String::new());
        spawn_forever(async {
            let _ = bridge::invoke::<_, ()>("store_remove", &json!({ "key": store_keys::ACCOUNT }))
                .await;
        });
    }

    fn set_notice(mut self, msg: &str) {
        self.notice.set(msg.into());
        if !msg.is_empty() {
            self.toasts.show(msg, Kind::Error);
        }
    }

    pub async fn verify(mut self) {
        let epoch = *self.epoch.peek();
        let Ok(res) = bridge::invoke0::<AccountStatus>("auth_get_account").await else {
            return;
        };
        if *self.epoch.peek() != epoch {
            return;
        }
        self.kept.set(keeps_session(&res));
        if res.renewed {
            cache::invalidate_all();
        }
        match res.reason.as_str() {
            _ if res.is_connected => {
                if let Some(acc) = res.account {
                    self.confirm(acc);
                }
            }
            "revoked"
                if self.account.peek().is_none()
                    && *self.player.check.peek() == SessionCheck::Expired => {}
            "revoked" => {
                self.set_notice(if res.message.is_empty() {
                    "Sua sessão foi revogada. Conecte-se novamente."
                } else {
                    &res.message
                });
                self.suspend();
                self.set_check(SessionCheck::Expired);
            }
            "signed-out" => {
                self.set_check(SessionCheck::Expired);
                if self.notice.peek().is_empty() {
                    self.set_notice(if res.message.is_empty() {
                        "Sua conta Google foi desconectada. Entre de novo."
                    } else {
                        &res.message
                    });
                }
            }
            "vault-unreadable" => self.toasts.show(
                "Não foi possível abrir a sessão salva. Tente reiniciar o app ou entre de novo.",
                Kind::Error,
            ),
            "no-session" if self.account.peek().is_some() => self.suspend(),
            _ => {}
        }
    }

    pub fn install(self) {
        spawn_forever(async {
            crate::dom::sleep_ms(HOLD_MS).await;
            cache::release();
        });
        spawn_forever(async move {
            let mut this = self;
            this.refresh_prefs().await;
            this.ready.set(true);
            this.apply_connected();
            if containment::YOUTUBE_PRIVATE_ENABLED {
                this.verify().await;
            }
            cache::release();
            if containment::SYNC_ENABLED {
                this.sync_cloud_silent().await;
            }
        });
        spawn_forever(async move {
            loop {
                let retry = *self.kept.peek()
                    && self.account.peek().is_none()
                    && *self.player.check.peek() != SessionCheck::Expired;
                crate::dom::sleep_ms(if retry { RETRY_MS } else { RECHECK_MS }).await;
                let known = self.account.peek().is_some() || *self.kept.peek();
                if containment::YOUTUBE_PRIVATE_ENABLED && known {
                    self.verify().await;
                }
            }
        });
        spawn_forever(async move {
            let _ = bridge::listen_forever(events::PLAYER_ACCOUNT, move |ok: bool| {
                self.on_player_account(ok);
            })
            .await;
        });
        spawn_forever(async move {
            let _ = bridge::listen_forever(events::SYNC_CHANGED, move |keys: Vec<String>| {
                if keys.is_empty() {
                    return;
                }
                let session = self;
                spawn_forever(async move {
                    session.reload_from_store().await;
                });
            })
            .await;
        });
    }

    pub async fn set_lyrics_external(mut self, enabled: bool) -> Result<(), String> {
        let prefs = bridge::invoke::<Value, Prefs>(
            "security_set_lyrics_external",
            &json!({ "enabled": enabled }),
        )
        .await
        .map_err(|e| e.message)?;
        self.prefs.set(prefs);
        Ok(())
    }

    pub async fn refresh_prefs(mut self) {
        if let Ok(p) = bridge::invoke0::<Prefs>("security_get_state").await {
            self.prefs.set(p);
        }
    }

    pub fn sync_library(mut self) {
        if *self.syncing.peek() {
            return;
        }
        self.syncing.set(true);
        spawn(async move {
            let mut s = self;
            let epoch = *s.epoch.peek();
            let res = bridge::invoke0::<AccountStatus>("auth_sync_library").await;
            if *s.epoch.peek() != epoch {
                s.syncing.set(false);
                return;
            }
            match res {
                Ok(r) if r.is_connected => {
                    if let Some(acc) = r.account {
                        s.confirm(acc);
                        s.last_sync.set("Agora mesmo".into());
                        cache::invalidate_all();
                        s.toasts.show("Biblioteca sincronizada", Kind::Success);
                    }
                }
                Ok(r) if r.reason == "revoked" || r.reason == "signed-out" => {
                    s.set_check(SessionCheck::Expired);
                    s.set_notice(if r.message.is_empty() {
                        "Sua conta Google foi desconectada. Entre de novo."
                    } else {
                        &r.message
                    });
                }
                Ok(r) if r.reason == "offline" => s.toasts.show(
                    "Sem conexão com os servidores do YouTube. Tente novamente em instantes.",
                    Kind::Error,
                ),
                Ok(_) => s
                    .toasts
                    .show("Não foi possível sincronizar agora.", Kind::Error),
                Err(_) => s
                    .toasts
                    .show("Falha de rede ao sincronizar a biblioteca", Kind::Error),
            }
            s.syncing.set(false);
        });
    }

    pub async fn refresh_cloud_sync(mut self) {
        let epoch = *self.epoch.peek();
        if let Ok(st) = bridge::invoke0::<SyncStatus>("sync_get_status").await {
            if *self.epoch.peek() == epoch {
                self.cloud_sync.set(st);
            }
        }
    }

    async fn reload_from_store(self) {
        if let Ok(Value::Object(state)) = bridge::invoke0::<Value>("store_get_all").await {
            theme::load_from_store(self.theme, &state);
            self.data.load(&state);
            self.player.load(&state);
            self.player.load_lyrics_prefs(&state);
        }
    }

    async fn apply_cloud_outcome(mut self, out: SyncOutcome) {
        self.cloud_sync.set(out.status);
        if !out.changed_keys.is_empty() {
            self.reload_from_store().await;
        }
    }

    pub async fn sync_cloud_silent(self) {
        self.refresh_cloud_sync().await;
        if !self.cloud_sync.peek().connected {
            return;
        }
        if let Ok(out) = bridge::invoke0::<SyncOutcome>("sync_now").await {
            self.apply_cloud_outcome(out).await;
        }
    }

    pub async fn sync_cloud_now(self) -> Result<(), String> {
        let out = bridge::invoke0::<SyncOutcome>("sync_now")
            .await
            .map_err(|e| e.message)?;
        let synced = out.synced;
        self.apply_cloud_outcome(out).await;
        sync_outcome_result(synced)
    }
}

fn sync_outcome_result(synced: bool) -> Result<(), String> {
    if synced {
        Ok(())
    } else {
        Err("A sincronização não foi concluída. Verifique a conexão e tente de novo.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_validation() {
        let ok = Account {
            is_connected: true,
            name: String::new(),
            ..Account::default()
        };
        assert!(is_account_valid(&ok));
        assert!(!is_account_valid(&Account {
            is_connected: false,
            ..ok.clone()
        }));
        assert!(!is_account_valid(&Account {
            email: "x@y".into(),
            ..ok.clone()
        }));
        assert!(is_account_valid(&Account {
            email: "a@b.co".into(),
            ..ok
        }));
    }

    #[test]
    fn only_a_missing_session_stops_the_rechecks() {
        let status = |reason: &str| AccountStatus {
            reason: reason.into(),
            ..AccountStatus::default()
        };
        for reason in ["offline", "revoked", "signed-out", "error"] {
            assert!(keeps_session(&status(reason)), "{reason}");
        }
        assert!(!keeps_session(&status("no-session")));
        assert!(!keeps_session(&status("vault-unreadable")));
    }

    #[test]
    fn account_switch_detection() {
        let a = Account {
            is_connected: true,
            channel_id: "UCaaa".into(),
            email: "a@b.co".into(),
            ..Account::default()
        };
        assert!(!is_account_switch(None, &a));
        assert!(!is_account_switch(Some(&a), &a));
        let renamed = Account {
            name: "Outro nome".into(),
            ..a.clone()
        };
        assert!(!is_account_switch(Some(&a), &renamed));
        let b = Account {
            channel_id: "UCbbb".into(),
            ..a.clone()
        };
        assert!(is_account_switch(Some(&a), &b));
        let mail = |e: &str| Account {
            is_connected: true,
            email: e.into(),
            ..Account::default()
        };
        assert!(!is_account_switch(Some(&mail("A@b.co")), &mail("a@B.co")));
        assert!(is_account_switch(Some(&mail("a@b.co")), &mail("c@d.co")));
        assert!(is_account_switch(Some(&mail("")), &a));
        assert!(is_account_switch(Some(&a), &mail("")));
    }

    #[test]
    fn cloud_sync_success_requires_synced_outcome() {
        assert!(sync_outcome_result(true).is_ok());
        assert!(sync_outcome_result(false).is_err());
    }
}
