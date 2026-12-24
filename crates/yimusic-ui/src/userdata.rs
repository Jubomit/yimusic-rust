use std::collections::{HashMap, HashSet};

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use yimusic_types::{is_local_id, is_track_id, store_keys, PlaylistCard, StoreSetArgs, Track};

use crate::bridge;
use crate::cache;
use crate::toast::{Kind, Toasts};

const MAX_HISTORY: usize = 100;
const MAX_SEARCH_HISTORY: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryItem {
    #[serde(flatten)]
    pub track: Track,
    #[serde(alias = "playedAt")]
    pub played_at: f64,
    pub position: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPlaylist {
    #[serde(flatten)]
    pub card: PlaylistCard,
    #[serde(alias = "savedAt")]
    pub saved_at: f64,
}

#[derive(Clone, Copy)]
pub struct UserData {
    pub liked: Signal<Vec<String>>,
    /// Índice O(1) para o coração de cada linha; mantido em sincronia com
    /// `liked`.
    liked_index: Signal<HashSet<String>>,
    pub liked_tracks: Signal<HashMap<String, Track>>,
    unliked: Signal<HashSet<String>>,
    pub likes_loading: Signal<bool>,
    pub history: Signal<Vec<HistoryItem>>,
    pub private: Signal<Vec<String>>,
    pub saved: Signal<Vec<SavedPlaylist>>,
    pub search_history: Signal<Vec<String>>,
    pub reconnect: Signal<bool>,
    pub connected: Signal<bool>,
    toasts: Toasts,
}

thread_local! {
    static HISTORY_SAVE_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn persist(key: &'static str, value: Value) {
    spawn_forever(async move {
        let args = StoreSetArgs {
            key: key.to_owned(),
            value,
        };
        let _ = bridge::invoke::<_, ()>("store_set", &args).await;
    });
}

fn strings(state: &Map<String, Value>, key: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    state
        .get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && seen.insert(s.to_string()))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn load_history(state: &Map<String, Value>) -> Vec<HistoryItem> {
    let Some(list) = state.get(store_keys::HISTORY).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in list {
        let Ok(mut item) = serde_json::from_value::<HistoryItem>(raw.clone()) else {
            continue;
        };
        if !is_track_id(&item.track.id) || !seen.insert(item.track.id.clone()) {
            continue;
        }
        if item.track.title.is_empty() {
            item.track.title = "Sem título".into();
        }
        if item.track.artist.is_empty() {
            item.track.artist = "Artista desconhecido".into();
        }
        if !item.played_at.is_finite() || item.played_at < 0.0 {
            item.played_at = 0.0;
        }
        item.position = if item.position.is_finite() && item.position > 0.0 {
            item.position.floor()
        } else {
            0.0
        };
        out.push(item);
        if out.len() >= MAX_HISTORY {
            break;
        }
    }
    out
}

impl UserData {
    pub fn new(toasts: Toasts) -> Self {
        Self {
            liked: Signal::new(Vec::new()),
            liked_index: Signal::new(HashSet::new()),
            liked_tracks: Signal::new(HashMap::new()),
            unliked: Signal::new(HashSet::new()),
            likes_loading: Signal::new(true),
            history: Signal::new(Vec::new()),
            private: Signal::new(Vec::new()),
            saved: Signal::new(Vec::new()),
            search_history: Signal::new(Vec::new()),
            reconnect: Signal::new(false),
            connected: Signal::new(false),
            toasts,
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        let liked = strings(state, store_keys::LIKED);
        self.liked_index.set(liked.iter().cloned().collect());
        self.liked.set(liked);
        self.history.set(load_history(state));
        self.private
            .set(strings(state, store_keys::PRIVATE_PLAYLISTS));
        let saved = state
            .get(store_keys::SAVED_PLAYLISTS)
            .and_then(|v| serde_json::from_value::<Vec<SavedPlaylist>>(v.clone()).ok())
            .unwrap_or_default();
        self.saved.set(
            saved
                .into_iter()
                .filter(|p| !p.card.id.is_empty())
                .collect(),
        );
        let mut search = strings(state, store_keys::SEARCH_HISTORY);
        search.truncate(MAX_SEARCH_HISTORY);
        self.search_history.set(search);
    }

    /// Limpa a memória sem gravar nada. Usado em logout/purga, quando o
    /// backend já apagou (ou vai apagar) o estado; gravar aqui ressuscitava o
    /// histórico antigo.
    pub fn reset(mut self) {
        HISTORY_SAVE_GEN.with(|g| g.set(g.get().wrapping_add(1)));
        self.clear_memory();
    }

    pub fn leave_account(mut self, keep_history: bool) {
        HISTORY_SAVE_GEN.with(|g| g.set(g.get().wrapping_add(1)));
        let mut history = self.history.peek().clone();
        if !keep_history {
            history.retain(|h| is_local_id(&h.track.id));
        }
        let mut liked = self.liked.peek().clone();
        liked.retain(|id| is_local_id(id));
        let mut tracks = self.liked_tracks.peek().clone();
        tracks.retain(|id, _| is_local_id(id));
        self.clear_memory();
        self.history.set(history);
        self.liked_index.set(liked.iter().cloned().collect());
        self.liked.set(liked);
        self.liked_tracks.set(tracks);
        self.save_liked();
        persist(store_keys::HISTORY, json!(*self.history.peek()));
    }

    fn clear_memory(&mut self) {
        self.liked.set(Vec::new());
        self.liked_index.set(HashSet::new());
        self.liked_tracks.set(Default::default());
        self.unliked.set(Default::default());
        self.likes_loading.set(false);
        self.history.set(Vec::new());
        self.private.set(Vec::new());
        self.saved.set(Vec::new());
        self.search_history.set(Vec::new());
        self.reconnect.set(false);
    }

    pub fn request_reconnect(mut self) {
        self.reconnect.set(true);
    }

    pub fn is_liked(&self, id: &str) -> bool {
        !id.is_empty() && self.liked_index.read().contains(id)
    }

    fn save_liked(&self) {
        persist(store_keys::LIKED, json!(*self.liked.peek()));
    }

    fn set_liked(mut self, id: &str, like: bool, track: Option<&Track>) {
        {
            let mut ids = self.liked.write();
            let mut index = self.liked_index.write();
            let has = index.contains(id);
            if like && !has {
                ids.push(id.to_owned());
                index.insert(id.to_owned());
            } else if !like {
                ids.retain(|x| x != id);
                index.remove(id);
            }
        }
        if like {
            if let Some(t) = track {
                self.liked_tracks.write().insert(id.to_owned(), t.clone());
            }
        } else {
            self.liked_tracks.write().remove(id);
        }
        self.save_liked();
    }

    pub fn toggle_like(mut self, track: &Track) {
        let id = track.id.clone();
        if id.is_empty() {
            return;
        }
        let will_like = !self.liked_index.peek().contains(&id);
        if will_like {
            self.unliked.write().remove(&id);
        } else {
            self.unliked.write().insert(id.clone());
        }
        let known = self
            .liked_tracks
            .peek()
            .get(&id)
            .cloned()
            .unwrap_or_else(|| track.clone());
        self.set_liked(&id, will_like, Some(&known));
        cache::drop_cache("liked");
        self.toasts.show(
            if will_like {
                "Adicionado às curtidas"
            } else {
                "Removido das curtidas"
            },
            Kind::Success,
        );
        if is_local_id(&id) || !*self.connected.peek() {
            return;
        }
        spawn_forever(async move {
            let res =
                bridge::invoke::<_, ()>("ytm_like", &json!({ "id": id, "like": will_like })).await;
            let Err(e) = res else { return };
            if !will_like {
                self.unliked.write().remove(&id);
            }
            self.set_liked(&id, !will_like, Some(&known));
            cache::drop_cache("liked");
            if e.needs_cookie {
                let data = self;
                self.toasts.show_action(
                    "Sua sessão do Google expirou: a curtida não foi salva. Reconecte e tente de novo.",
                    Kind::Error,
                    "Reconectar",
                    move || data.request_reconnect(),
                );
            } else {
                self.toasts.show(
                    if e.offline {
                        "Sem conexão: não foi possível sincronizar a curtida"
                    } else {
                        "Não foi possível sincronizar a curtida"
                    },
                    Kind::Error,
                );
            }
        });
    }

    pub fn merge_account_likes(mut self, tracks: &[Track], complete: bool, own: &HashSet<String>) {
        let unliked = self.unliked.peek().clone();
        let mut next: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |id: &str, next: &mut Vec<String>| {
            if !id.is_empty() && !unliked.contains(id) && seen.insert(id.to_owned()) {
                next.push(id.to_owned());
            }
        };
        for t in tracks {
            add(&t.id, &mut next);
        }
        for id in self.liked_tracks.peek().keys() {
            add(id, &mut next);
        }
        for id in self.liked.peek().iter() {
            if !complete || is_local_id(id) || own.contains(id) {
                add(id, &mut next);
            }
        }
        self.likes_loading.set(false);
        if *self.liked.peek() != next {
            self.liked_index.set(next.iter().cloned().collect());
            self.liked.set(next);
            self.save_liked();
        }
    }

    pub fn likes_settled(mut self) {
        self.likes_loading.set(false);
    }

    pub fn add_account_likes(mut self, tracks: &[Track]) {
        let unliked = self.unliked.peek().clone();
        let mut changed = false;
        {
            let mut ids = self.liked.write();
            let mut index = self.liked_index.write();
            for t in tracks {
                if !t.id.is_empty() && !unliked.contains(&t.id) && index.insert(t.id.clone()) {
                    ids.push(t.id.clone());
                    changed = true;
                }
            }
        }
        if changed {
            self.save_liked();
        }
    }

    pub fn resume_position(&self, id: &str) -> f64 {
        let h = self.history.peek();
        let Some(item) = h.iter().find(|x| x.track.id == id) else {
            return 0.0;
        };
        let (pos, dur) = (item.position, item.track.duration);
        if !pos.is_finite() || pos <= 30.0 || (dur > 0.0 && pos >= dur * 0.95) {
            0.0
        } else {
            pos
        }
    }

    pub fn record_play(mut self, track: &Track, left: Option<(String, f64)>) {
        if !is_track_id(&track.id) {
            return;
        }
        {
            let mut h = self.history.write();
            if let Some((id, time)) = left.filter(|(_, t)| *t > 1.0) {
                if let Some(item) = h.iter_mut().find(|x| x.track.id == id) {
                    item.position = time.floor();
                }
            }
            h.retain(|x| x.track.id != track.id);
            let mut t = track.clone();
            t.copies = None;
            t.set_video_ids.clear();
            t.added_at = None;
            h.insert(
                0,
                HistoryItem {
                    track: t,
                    played_at: js_sys::Date::now(),
                    position: 0.0,
                },
            );
            h.truncate(MAX_HISTORY);
        }
        // UI-25-04: pulos seguidos geravam uma gravação do histórico inteiro
        // por faixa; agora só a última, 2 s depois da última troca.
        let gen = HISTORY_SAVE_GEN.with(|g| {
            g.set(g.get().wrapping_add(1));
            g.get()
        });
        spawn_forever(async move {
            crate::dom::sleep_ms(2000).await;
            if HISTORY_SAVE_GEN.with(|g| g.get()) == gen {
                persist(store_keys::HISTORY, json!(*self.history.peek()));
            }
        });
    }

    pub fn describe(mut self, id: &str, title: &str, artist: &str) {
        let stale =
            |h: &HistoryItem| h.track.id == id && h.track.title == crate::youtube::PLACEHOLDER;
        if !self.history.peek().iter().any(stale) {
            return;
        }
        for h in self.history.write().iter_mut().filter(|h| stale(h)) {
            h.track.title = title.to_owned();
            h.track.artist = artist.to_owned();
        }
        persist(store_keys::HISTORY, json!(*self.history.peek()));
    }

    pub fn remove_from_history(mut self, id: &str) {
        self.history.write().retain(|x| x.track.id != id);
        persist(store_keys::HISTORY, json!(*self.history.peek()));
    }

    pub fn clear_history(mut self) {
        // Cancela qualquer save adiado antes de remover a chave; sem isto um
        // timer em voo podia regravar o histórico logo depois do clear.
        HISTORY_SAVE_GEN.with(|g| g.set(g.get().wrapping_add(1)));
        self.history.set(Vec::new());
        let toasts = self.toasts;
        spawn_forever(async move {
            if bridge::invoke::<_, ()>("store_remove", &json!({ "key": store_keys::HISTORY }))
                .await
                .is_err()
            {
                toasts.show(
                    "Não foi possível apagar o histórico agora. Tente novamente.",
                    Kind::Error,
                );
            }
        });
    }

    pub fn is_private(&self, id: &str) -> bool {
        !id.is_empty() && self.private.read().iter().any(|x| x == id)
    }

    pub fn toggle_private(mut self, id: &str) -> bool {
        if id.is_empty() || id == "LM" {
            return false;
        }
        let make_private = !self.private.peek().iter().any(|x| x == id);
        if make_private {
            self.private.write().push(id.to_owned());
        } else {
            self.private.write().retain(|x| x != id);
        }
        persist(store_keys::PRIVATE_PLAYLISTS, json!(*self.private.peek()));
        make_private
    }

    pub fn is_saved(&self, id: &str) -> bool {
        !id.is_empty() && self.saved.read().iter().any(|p| p.card.id == id)
    }

    pub fn save_playlist(mut self, pl: &PlaylistCard) {
        if pl.id.is_empty() || self.saved.peek().iter().any(|p| p.card.id == pl.id) {
            return;
        }
        let card = PlaylistCard {
            id: pl.id.clone(),
            kind: "playlist".into(),
            browse_id: pl.browse_id.clone(),
            title: if pl.title.is_empty() {
                "Playlist".into()
            } else {
                pl.title.clone()
            },
            subtitle: if pl.subtitle.is_empty() {
                "Salva da comunidade".into()
            } else {
                pl.subtitle.clone()
            },
            cover: pl.cover.clone(),
        };
        self.saved.write().insert(
            0,
            SavedPlaylist {
                card,
                saved_at: js_sys::Date::now(),
            },
        );
        persist(store_keys::SAVED_PLAYLISTS, json!(*self.saved.peek()));
    }

    /// Remove e devolve o card com a posição original, para o toast “Desfazer”.
    pub fn take_saved(mut self, id: &str) -> Option<(usize, SavedPlaylist)> {
        let at = self.saved.peek().iter().position(|p| p.card.id == id)?;
        let removed = {
            let mut saved = self.saved.write();
            saved.remove(at)
        };
        persist(store_keys::SAVED_PLAYLISTS, json!(*self.saved.peek()));
        Some((at, removed))
    }

    pub fn restore_saved(mut self, at: usize, entry: SavedPlaylist) {
        if entry.card.id.is_empty() || self.saved.peek().iter().any(|p| p.card.id == entry.card.id)
        {
            return;
        }
        let mut saved = self.saved.write();
        let at = at.min(saved.len());
        saved.insert(at, entry);
        drop(saved);
        persist(store_keys::SAVED_PLAYLISTS, json!(*self.saved.peek()));
    }

    pub fn toggle_saved(self, pl: &PlaylistCard) {
        if self.saved.peek().iter().any(|p| p.card.id == pl.id) {
            if let Some((at, entry)) = self.take_saved(&pl.id) {
                self.toasts.show_action(
                    "Removida das playlists salvas",
                    Kind::Info,
                    "Desfazer",
                    move || {
                        let data = self;
                        data.restore_saved(at, entry.clone());
                        data.toasts.show("Playlist restaurada", Kind::Success);
                    },
                );
            }
        } else {
            self.save_playlist(pl);
            self.toasts
                .show("Salva na biblioteca: Playlists Salvas", Kind::Success);
        }
    }

    pub fn remember_search(mut self, term: &str) {
        let clean: String = term.trim().chars().take(100).collect();
        if clean.chars().count() < 2 {
            return;
        }
        let lower = clean.to_lowercase();
        if self
            .search_history
            .peek()
            .first()
            .is_some_and(|t| t.to_lowercase() == lower)
        {
            return;
        }
        {
            let mut h = self.search_history.write();
            h.retain(|t| t.to_lowercase() != lower);
            h.insert(0, clean);
            h.truncate(MAX_SEARCH_HISTORY);
        }
        persist(
            store_keys::SEARCH_HISTORY,
            json!(*self.search_history.peek()),
        );
    }

    pub fn clear_search_history(mut self) {
        self.search_history.set(Vec::new());
        let toasts = self.toasts;
        spawn_forever(async move {
            if bridge::invoke::<_, ()>(
                "store_remove",
                &json!({ "key": store_keys::SEARCH_HISTORY }),
            )
            .await
            .is_err()
            {
                toasts.show(
                    "Não foi possível apagar a busca recente agora.",
                    Kind::Error,
                );
            }
        });
    }
}
