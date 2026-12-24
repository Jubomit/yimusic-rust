use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use yimusic_types::{is_track_id, store_keys, StoreSetArgs, Track};

use crate::bridge;
use crate::toast::{Kind, Toasts};

const MAX_PLAYLISTS: usize = 200;
const MAX_TRACKS: usize = 2000;
const MAX_NAME: usize = 80;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy)]
pub struct Playlists {
    pub list: Signal<Vec<Playlist>>,
    toasts: Toasts,
}

pub fn is_own_playlist(id: &str) -> bool {
    id.starts_with("pl-")
}

pub fn clean_name(raw: &str) -> Option<String> {
    let name: String = raw.trim().chars().take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

pub fn parse(value: Option<&Value>) -> Vec<Playlist> {
    let list = value
        .and_then(|v| serde_json::from_value::<Vec<Playlist>>(v.clone()).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter(|p| !p.id.is_empty())
        .take(MAX_PLAYLISTS)
        .map(|mut p| {
            p.name = clean_name(&p.name).unwrap_or_else(|| "Playlist".into());
            p.tracks.retain(|t| is_track_id(&t.id));
            p.tracks.truncate(MAX_TRACKS);
            p
        })
        .collect()
}

impl Playlists {
    pub fn new(toasts: Toasts) -> Self {
        Self {
            list: Signal::new(Vec::new()),
            toasts,
        }
    }

    pub fn load(mut self, state: &Map<String, Value>) {
        self.list.set(parse(state.get(store_keys::LOCAL_PLAYLISTS)));
    }

    fn save(self) {
        let value = json!(*self.list.peek());
        dioxus::core::spawn_forever(async move {
            let args = StoreSetArgs {
                key: store_keys::LOCAL_PLAYLISTS.into(),
                value,
            };
            if bridge::invoke::<_, ()>("store_set", &args).await.is_err() {
                self.toasts
                    .show("Não foi possível salvar a playlist.", Kind::Error);
            }
        });
    }

    pub fn get(&self, id: &str) -> Option<Playlist> {
        self.list.read().iter().find(|p| p.id == id).cloned()
    }

    pub fn create(mut self, name: &str, tracks: Vec<Track>) -> Option<String> {
        let name = clean_name(name)?;
        if self.list.peek().len() >= MAX_PLAYLISTS {
            self.toasts
                .show("Você chegou ao limite de playlists.", Kind::Error);
            return None;
        }
        let id = format!(
            "pl-{:x}-{:04x}",
            js_sys::Date::now() as u64,
            (js_sys::Math::random() * 65535.0) as u32
        );
        self.list.write().push(Playlist {
            id: id.clone(),
            name: name.clone(),
            tracks,
        });
        self.save();
        self.toasts
            .show(format!("Playlist \"{name}\" criada"), Kind::Success);
        Some(id)
    }

    pub fn rename(mut self, id: &str, name: &str) {
        let Some(name) = clean_name(name) else { return };
        if let Some(p) = self.list.write().iter_mut().find(|p| p.id == id) {
            p.name = name;
        }
        self.save();
    }

    pub fn add(mut self, id: &str, track: &Track) {
        let outcome = {
            let mut list = self.list.write();
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.tracks.iter().any(|t| t.id == track.id) {
                Err(format!("Já está em \"{}\"", p.name))
            } else if p.tracks.len() >= MAX_TRACKS {
                Err(format!("\"{}\" está cheia", p.name))
            } else {
                p.tracks.push(track.clone());
                Ok(format!("Adicionada a \"{}\"", p.name))
            }
        };
        match outcome {
            Ok(text) => {
                self.save();
                self.toasts.show(text, Kind::Success);
            }
            Err(text) => self.toasts.show(text, Kind::Info),
        }
    }

    pub fn take(mut self, id: &str, track_id: &str) {
        let taken = {
            let mut list = self.list.write();
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return;
            };
            let at = p.tracks.iter().position(|t| t.id == track_id);
            at.map(|at| (at, p.tracks.remove(at)))
        };
        let Some((at, track)) = taken else { return };
        self.save();
        let id = id.to_owned();
        self.toasts
            .show_action("Removida da playlist", Kind::Info, "Desfazer", move || {
                let mut this = self;
                if let Some(p) = this.list.write().iter_mut().find(|p| p.id == id) {
                    let at = at.min(p.tracks.len());
                    p.tracks.insert(at, track.clone());
                }
                this.save();
            });
    }

    pub fn remove(mut self, id: &str) {
        let removed = {
            let mut list = self.list.write();
            let at = list.iter().position(|p| p.id == id);
            at.map(|at| (at, list.remove(at)))
        };
        let Some((at, playlist)) = removed else {
            return;
        };
        self.save();
        self.toasts.show_action(
            format!("Playlist \"{}\" apagada", playlist.name),
            Kind::Info,
            "Desfazer",
            move || {
                let mut this = self;
                {
                    let mut list = this.list.write();
                    let at = at.min(list.len());
                    list.insert(at, playlist.clone());
                }
                this.save();
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_playlists_are_validated() {
        let list = parse(Some(&json!([
            { "id": "a", "name": "  Foco ", "tracks": [{ "id": "dQw4w9WgXcQ" }, { "id": "../x" }] },
            { "id": "", "name": "sem id" },
            { "id": "b", "name": "   " }
        ])));
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].name.as_str(), list[0].tracks.len()), ("Foco", 1));
        assert_eq!(list[1].name, "Playlist");
        assert!(parse(Some(&json!({}))).is_empty());
    }
}
