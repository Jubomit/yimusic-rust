use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};
use wasm_bindgen::JsCast;
use yimusic_types::{is_video_id, store_keys, StoreSetArgs, Track};

use crate::bridge;
use crate::dom::{self, Listener};
use crate::engine::EngineState;
use crate::state::Player;

const ORIGIN: &str = "http://yimusic-youtube.localhost";
const FRAME_ID: &str = "youtube-frame";
const MAX_LINKS: usize = 200;
pub const PLACEHOLDER: &str = "Vídeo do YouTube";

#[derive(Clone, Default)]
struct Wanted {
    load: Option<Value>,
    volume: f64,
}

thread_local! {
    static WANTED: std::cell::RefCell<Wanted> = std::cell::RefCell::new(Wanted::default());
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct About {
    video_id: String,
    title: String,
    author: String,
}

#[derive(Clone, Copy)]
pub struct Links {
    pub list: Signal<Vec<Track>>,
}

fn post(message: &Value) {
    let Some(frame) = dom::document()
        .and_then(|d| d.get_element_by_id(FRAME_ID))
        .and_then(|e| e.dyn_into::<web_sys::HtmlIFrameElement>().ok())
        .and_then(|f| f.content_window())
    else {
        return;
    };
    if let Ok(value) = js_sys::JSON::parse(&message.to_string()) {
        let _ = frame.post_message(&value, ORIGIN);
    }
}

pub fn send(kind: &'static str, value: Value) {
    WANTED.with(|w| {
        let mut w = w.borrow_mut();
        match kind {
            "volume" => w.volume = value.as_f64().unwrap_or(0.0),
            "play" | "pause" => {
                if let Some(load) = w.load.as_mut() {
                    load["autoplay"] = json!(kind == "play");
                }
            }
            "seek" => {
                if let Some(load) = w.load.as_mut() {
                    load["at"] = value.clone();
                }
            }
            _ => {}
        }
    });
    post(&json!({ "type": kind, "value": value }));
}

pub fn load(id: &str, at: f64, autoplay: bool, token: u64) {
    let message =
        json!({ "type": "load", "id": id, "at": at, "autoplay": autoplay, "token": token });
    WANTED.with(|w| w.borrow_mut().load = Some(message.clone()));
    post(&message);
}

fn replay() {
    let wanted = WANTED.with(|w| w.borrow().clone());
    post(&json!({ "type": "volume", "value": wanted.volume }));
    if let Some(load) = wanted.load {
        post(&load);
    }
}

pub fn install(player: Player) {
    let listener = Listener::window("message", false, move |e| {
        let Some(message) = e.dyn_ref::<web_sys::MessageEvent>() else {
            return;
        };
        if message.origin() != ORIGIN {
            return;
        }
        let Ok(data) = serde_wasm_bindgen::from_value::<Value>(message.data()) else {
            return;
        };
        match data.get("type").and_then(Value::as_str) {
            Some("ready") => replay(),
            Some("state") => {
                if let Ok(state) = serde_json::from_value::<EngineState>(data) {
                    let mut p = player;
                    p.on_state(state);
                }
            }
            Some("about") => {
                if let Ok(about) = serde_json::from_value::<About>(data) {
                    describe(player, &about);
                }
            }
            _ => {}
        }
    });
    if let Some(l) = listener {
        std::mem::forget(l);
    }
}

fn apply(track: &mut Track, about: &About) {
    track.title.clone_from(&about.title);
    track.artist.clone_from(&about.author);
}

fn describe(player: Player, about: &About) {
    let mut current = player.current;
    if current.peek().id == about.video_id && current.peek().title == PLACEHOLDER {
        apply(&mut current.write(), about);
    }
    let mut queue = player.queue;
    let stale = |t: &Track| t.id == about.video_id && t.title == PLACEHOLDER;
    if queue.peek().iter().any(stale) {
        for t in queue.write().iter_mut().filter(|t| stale(t)) {
            apply(t, about);
        }
    }
    player
        .data
        .describe(&about.video_id, &about.title, &about.author);
    player.links.describe(about);
}

pub fn video_id(link: &str) -> Option<String> {
    let link = link.trim();
    if is_video_id(link) {
        return Some(link.to_owned());
    }
    let rest = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let id = match host.as_str() {
        "youtu.be" => path.split(['?', '&', '#', '/']).next()?,
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            if let Some(tail) = ["shorts/", "embed/", "live/"]
                .iter()
                .find_map(|p| path.strip_prefix(p))
            {
                tail.split(['?', '&', '#', '/']).next()?
            } else {
                let query = path.strip_prefix("watch?")?;
                query
                    .split(['&', '#'])
                    .find_map(|pair| pair.strip_prefix("v="))?
            }
        }
        _ => return None,
    };
    is_video_id(id).then(|| id.to_owned())
}

pub fn track_for(id: &str) -> Track {
    Track {
        id: id.to_owned(),
        title: PLACEHOLDER.into(),
        artist: "YouTube".into(),
        cover: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
        added_at: Some(js_sys::Date::now()),
        ..Track::default()
    }
}

impl Links {
    pub fn new() -> Self {
        Self {
            list: Signal::new(Vec::new()),
        }
    }

    pub fn load(mut self, state: &serde_json::Map<String, Value>) {
        let list = state
            .get(store_keys::YOUTUBE_LINKS)
            .and_then(|v| serde_json::from_value::<Vec<Track>>(v.clone()).ok())
            .unwrap_or_default();
        self.list.set(
            list.into_iter()
                .filter(|t| is_video_id(&t.id))
                .take(MAX_LINKS)
                .collect(),
        );
    }

    fn save(self) {
        let value = json!(*self.list.peek());
        dioxus::core::spawn_forever(async move {
            let args = StoreSetArgs {
                key: store_keys::YOUTUBE_LINKS.into(),
                value,
            };
            let _ = bridge::invoke::<_, ()>("store_set", &args).await;
        });
    }

    pub fn add(mut self, id: &str) -> Track {
        let found = self.list.peek().iter().find(|t| t.id == id).cloned();
        if let Some(track) = found {
            return track;
        }
        let track = track_for(id);
        {
            let mut list = self.list.write();
            list.insert(0, track.clone());
            list.truncate(MAX_LINKS);
        }
        self.save();
        track
    }

    pub fn remove(mut self, id: &str) {
        self.list.write().retain(|t| t.id != id);
        self.save();
    }

    fn describe(mut self, about: &About) {
        let stale = |t: &Track| {
            t.id == about.video_id && (t.title != about.title || t.artist != about.author)
        };
        if !self.list.peek().iter().any(stale) {
            return;
        }
        for t in self.list.write().iter_mut().filter(|t| stale(t)) {
            apply(t, about);
        }
        self.save();
    }
}

#[component]
pub fn YouTubeDock() -> Element {
    let player = use_context::<Player>();
    if !*player.video_open.read() {
        return rsx! {};
    }
    rsx! {
        aside { class: "youtube-dock", "aria-label": "Player do YouTube",
            iframe {
                id: FRAME_ID,
                class: "youtube-frame",
                src: "{ORIGIN}/",
                title: "Player do YouTube",
                allow: "autoplay; encrypted-media; fullscreen",
                onload: move |_| post(&json!({ "type": "hello" })),
            }
            div { class: "youtube-note",
                p { "Tocando pelo player oficial do YouTube." }
                p { "Equalizador, crossfade e volume nivelado só funcionam nas suas músicas. O vídeo pausa se você minimizar a janela." }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::video_id;

    #[test]
    fn links_are_recognized() {
        for link in [
            "dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s",
            "https://music.youtube.com/watch?list=x&v=dQw4w9WgXcQ",
            "youtu.be/dQw4w9WgXcQ?si=abc",
            "https://youtube.com/shorts/dQw4w9WgXcQ",
        ] {
            assert_eq!(video_id(link).as_deref(), Some("dQw4w9WgXcQ"), "{link}");
        }
        for link in [
            "",
            "https://evil.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/playlist?list=PL123",
            "https://youtu.be/curto",
        ] {
            assert_eq!(video_id(link), None, "{link}");
        }
    }
}
