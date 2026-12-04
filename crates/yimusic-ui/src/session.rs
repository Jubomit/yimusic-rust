use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use yimusic_types::{
    events, store_keys, Account, AccountStatus, StoreSetArgs, SyncOutcome, SyncStatus,
};

use crate::bridge;
use crate::cache;
use crate::components::trackmenu::TrackMenuCtx;
use crate::state::{Nav, Player, Tab};
use crate::theme::{self, ThemeCtx};
use crate::toast::{Kind, Toasts};
use crate::userdata::UserData;

const RECHECK_MS: i32 = 10 * 60 * 1000;

pub fn is_account_valid(a: &Account) -> bool {
    a.is_connected
        && (a.email.is_empty()
            || (a.email.contains('@') && a.email.contains('.') && a.email.len() >= 5))
}

/// Identidade estável da conta: o canal, ou o e-mail quando não há canal.
fn account_key(a: &Account) -> String {
    let channel = a.channel_id.trim();
    if channel.is_empty() {
        a.email.trim().to_lowercase()
    } else {
        channel.to_owned()
    }
}

/// UI-25-03: `connect` com outra conta (sem "Sair" no meio) não pode herdar
/// curtidas, histórico, busca nem a fila da conta anterior. Identidade
/// conhecida de um lado só conta como troca, para nunca vazar dados; sem
/// identidade nos dois lados não há como distinguir e nada é limpo (senão
/// cada `verify` do boot apagaria os dados da própria conta).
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

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LockState {
    pub locked: bool,
    pub has_pin: bool,
    pub auto_lock_minutes: u32,
    pub auto_lock_options: Vec<u32>,
    pub lyrics_external: bool,
    pub unreadable: bool,
    pub pin_min: usize,
    pub pin_max: usize,
}

impl Default for LockState {
    fn default() -> Self {
        Self {
            locked: false,
            has_pin: false,
            auto_lock_minutes: 0,
            auto_lock_options: vec![0, 1, 5, 15, 30, 60],
            lyrics_external: true,
            unreadable: false,
            pin_min: 8,
            pin_max: 32,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LockResult {
    pub success: bool,
    pub error: Option<String>,
    pub retry_after_ms: Option<f64>,
    pub needs_pin: bool,
    pub state: Option<LockState>,
}

#[derive(Clone, Copy)]
pub struct Session {
    pub account: Signal<Option<Account>>,
    pub notice: Signal<String>,
    pub syncing: Signal<bool>,
    pub ready: Signal<bool>,
    pub lock: Signal<LockState>,
    pub last_sync: Signal<String>,
    pub cloud_sync: Signal<SyncStatus>,
    epoch: Signal<u32>,
    player: Player,
    data: UserData,
    nav: Nav,
    menu: TrackMenuCtx,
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
    pub fn new(
        player: Player,
        data: UserData,
        nav: Nav,
        menu: TrackMenuCtx,
        theme: ThemeCtx,
        toasts: Toasts,
    ) -> Self {
        Self {
            account: Signal::new(None),
            notice: Signal::new(String::new()),
            syncing: Signal::new(false),
            ready: Signal::new(false),
            lock: Signal::new(LockState::default()),
            last_sync: Signal::new("Agora mesmo".into()),
            cloud_sync: Signal::new(SyncStatus::default()),
            epoch: Signal::new(0),
            player,
            data,
            nav,
            menu,
            theme,
            toasts,
        }
    }

    pub fn locked(&self) -> bool {
        self.lock.read().locked
    }

    pub fn valid(&self) -> bool {
        self.account.read().as_ref().is_some_and(is_account_valid)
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
                self.apply_account_ok();
            }
        }
    }

    fn apply_account_ok(&self) {
        let mut p = self.player;
        p.account_ok.set(self.valid() && !self.lock.peek().locked);
    }

    pub fn connect(mut self, acc: Account) -> bool {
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
            let mut player = self.player;
            player.reset_playback();
            self.data.reset_keep_history();
            cache::invalidate_all();
            // A navegação (busca, aba, playlist, artista) também é da conta.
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
        self.notice.set(String::new());
        self.apply_account_ok();
        true
    }

    pub fn disconnect(mut self) {
        *self.epoch.write() += 1;
        let mut player = self.player;
        player.reset_playback();
        self.data.reset();
        self.account.set(None);
        player.show_account_modal.set(false);
        player.account_ok.set(false);
        cache::invalidate_all();
        let mut nav = self.nav;
        nav.tab.set(Tab::Home);
        nav.mood.set("all".into());
        nav.search.set(String::new());
        nav.playlist.set(None);
        nav.artist.set(None);
        nav.artist_return.set(None);
        // UI-25-12: o status e o "última sincronização" da conta anterior
        // não podem aparecer para a próxima.
        self.cloud_sync.set(SyncStatus::default());
        self.last_sync.set(String::new());
        spawn_forever(async {
            for key in [store_keys::ACCOUNT, store_keys::SESSION] {
                let _ = bridge::invoke::<_, ()>("store_remove", &json!({ "key": key })).await;
            }
        });
    }

    fn set_notice(mut self, msg: &str) {
        self.notice.set(msg.into());
        if !msg.is_empty() {
            self.toasts.show(msg, Kind::Error);
        }
    }

    pub async fn verify(self) {
        let epoch = *self.epoch.peek();
        let Ok(res) = bridge::invoke0::<AccountStatus>("auth_get_account").await else {
            return;
        };
        if *self.epoch.peek() != epoch {
            return;
        }
        match res.reason.as_str() {
            "app-locked" => {}
            _ if res.is_connected => {
                if let Some(acc) = res.account {
                    self.connect(acc);
                }
            }
            "revoked" => {
                self.set_notice(if res.message.is_empty() {
                    "Sua sessão foi revogada. Conecte-se novamente."
                } else {
                    &res.message
                });
                self.disconnect();
            }
            "signed-out" => {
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
            "no-session" if self.account.peek().is_some() => self.disconnect(),
            _ => {}
        }
    }

    pub fn install(self) {
        spawn_forever(async move {
            let mut this = self;
            match bridge::invoke0::<LockState>("security_get_state").await {
                Ok(s) => this.lock.set(s),
                Err(_) => this.lock.set(LockState {
                    locked: true,
                    unreadable: true,
                    ..LockState::default()
                }),
            }
            this.ready.set(true);
            this.apply_account_ok();
            let _ = bridge::listen_forever("security:locked", move |locked: bool| {
                let mut s = this;
                s.lock.write().locked = locked;
                s.apply_account_ok();
                if locked {
                    s.on_locked();
                } else {
                    cache::invalidate_all();
                    spawn_forever(async move {
                        s.verify().await;
                        s.sync_cloud_silent().await;
                    });
                }
            })
            .await;
            if !this.lock.peek().locked {
                this.verify().await;
                this.sync_cloud_silent().await;
            }
        });
        spawn_forever(async move {
            loop {
                crate::dom::sleep_ms(RECHECK_MS).await;
                if self.account.peek().is_some() && !self.lock.peek().locked {
                    self.verify().await;
                }
            }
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

    fn on_locked(&self) {
        let mut p = self.player;
        p.show_lyrics.set(false);
        p.show_visualizer.set(false);
        p.show_equalizer.set(false);
        p.show_queue.set(false);
        p.show_now_playing.set(false);
        p.mini.set(false);
        p.show_account_modal.set(false);
        let mut n = self.nav;
        n.show_shortcuts.set(false);
        let mut m = self.menu;
        m.close_all();
    }

    pub async fn security(mut self, cmd: &str, args: Value) -> LockResult {
        let res = bridge::invoke::<Value, LockResult>(cmd, &args)
            .await
            .unwrap_or_else(|e| LockResult {
                error: Some(e.message),
                ..LockResult::default()
            });
        if let Some(s) = res.state.clone() {
            self.lock.set(s);
        } else if cmd == "security_unlock" && res.success {
            self.lock.write().locked = false;
        }
        self.apply_account_ok();
        res
    }

    pub async fn refresh_lock(mut self) {
        if let Ok(s) = bridge::invoke0::<LockState>("security_get_state").await {
            self.lock.set(s);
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
                        s.connect(acc);
                        s.last_sync.set("Agora mesmo".into());
                        cache::invalidate_all();
                        s.toasts.show("Biblioteca sincronizada", Kind::Success);
                    }
                }
                Ok(r) if r.reason == "revoked" || r.reason == "signed-out" => {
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
        // Resposta que chega depois de um `disconnect` é da conta anterior.
        let epoch = *self.epoch.peek();
        if let Ok(st) = bridge::invoke0::<SyncStatus>("sync_get_status").await {
            if *self.epoch.peek() == epoch {
                self.cloud_sync.set(st);
            }
        }
    }

    async fn reload_from_store(self) {
        if self.lock.peek().locked {
            return;
        }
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
    fn account_switch_detection() {
        let a = Account {
            is_connected: true,
            channel_id: "UCaaa".into(),
            email: "a@b.co".into(),
            ..Account::default()
        };
        // Primeira conexão e reconexão da mesma conta não limpam nada.
        assert!(!is_account_switch(None, &a));
        assert!(!is_account_switch(Some(&a), &a));
        // Mesmo canal com nome/avatar atualizados continua a mesma conta.
        let renamed = Account {
            name: "Outro nome".into(),
            ..a.clone()
        };
        assert!(!is_account_switch(Some(&a), &renamed));
        // Canal diferente é outra conta.
        let b = Account {
            channel_id: "UCbbb".into(),
            ..a.clone()
        };
        assert!(is_account_switch(Some(&a), &b));
        // Sem canal, o e-mail decide (sem diferenciar caixa).
        let mail = |e: &str| Account {
            is_connected: true,
            email: e.into(),
            ..Account::default()
        };
        assert!(!is_account_switch(Some(&mail("A@b.co")), &mail("a@B.co")));
        assert!(is_account_switch(Some(&mail("a@b.co")), &mail("c@d.co")));
        // Identidade desconhecida de um lado conta como troca.
        assert!(is_account_switch(Some(&mail("")), &a));
        assert!(is_account_switch(Some(&a), &mail("")));
    }

    #[test]
    fn cloud_sync_success_requires_synced_outcome() {
        assert!(sync_outcome_result(true).is_ok());
        assert!(sync_outcome_result(false).is_err());
    }
}
