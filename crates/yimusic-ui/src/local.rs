use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::json;
use yimusic_types::{events, Track};

use crate::bridge;
use crate::toast::{Kind, Toasts};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Report {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub moved: usize,
    pub failed: usize,
}

#[derive(Clone, Copy)]
pub struct Local {
    pub tracks: Signal<Rc<Vec<Track>>>,
    pub loading: Signal<bool>,
    pub busy: Signal<bool>,
    pub progress: Signal<Progress>,
    toasts: Toasts,
}

fn songs(n: usize) -> String {
    format!("{n} {}", if n == 1 { "música" } else { "músicas" })
}

pub fn summary(r: Report) -> (String, Kind) {
    let mut parts = Vec::new();
    if r.added > 0 {
        parts.push(format!("{} na biblioteca", songs(r.added)));
    }
    if r.updated > 0 {
        parts.push(format!("{} com dados novos", songs(r.updated)));
    }
    if r.moved > 0 {
        let verb = if r.moved == 1 { "mudou" } else { "mudaram" };
        parts.push(format!("{} {verb} de lugar", songs(r.moved)));
    }
    if r.removed > 0 {
        parts.push(format!("{} fora da pasta", songs(r.removed)));
    }
    if r.failed > 0 {
        parts.push(format!("{} sem suporte ou com defeito", songs(r.failed)));
    }
    if parts.is_empty() {
        return ("Nada novo por aqui.".into(), Kind::Info);
    }
    let kind = if r.failed > 0 && r.added + r.updated == 0 {
        Kind::Error
    } else {
        Kind::Success
    };
    (format!("{}.", parts.join(", ")), kind)
}

impl Local {
    pub fn new(toasts: Toasts) -> Self {
        Self {
            tracks: Signal::new(Rc::new(Vec::new())),
            loading: Signal::new(true),
            busy: Signal::new(false),
            progress: Signal::new(Progress::default()),
            toasts,
        }
    }

    async fn reload(mut self) {
        match bridge::invoke0::<Vec<Track>>("local_list").await {
            Ok(list) => self.tracks.set(Rc::new(list)),
            Err(e) => self.toasts.show(e.message, Kind::Error),
        }
        self.loading.set(false);
    }

    pub fn install(self) {
        spawn_forever(async move { self.reload().await });
        spawn_forever(async move {
            let _ = bridge::listen_raw(events::LOCAL_CHANGED, move |_| {
                spawn_forever(async move { self.reload().await });
            })
            .await;
        });
        spawn_forever(async move {
            let mut progress = self.progress;
            let _ = bridge::listen_forever(events::LOCAL_PROGRESS, move |p: Progress| {
                progress.set(p);
            })
            .await;
        });
    }

    fn run(mut self, command: &'static str, args: serde_json::Value) {
        if *self.busy.peek() {
            return;
        }
        self.busy.set(true);
        self.progress.set(Progress::default());
        spawn_forever(async move {
            match bridge::invoke::<_, Report>(command, &args).await {
                Ok(r) if command == "local_add" && r == Report::default() => {}
                Ok(r) => {
                    let (text, kind) = summary(r);
                    self.toasts.show(text, kind);
                }
                Err(e) => self.toasts.show(e.message, Kind::Error),
            }
            self.busy.set(false);
            self.progress.set(Progress::default());
        });
    }

    pub fn add(self, folder: bool) {
        self.run("local_add", json!({ "folder": folder }));
    }

    pub fn refresh(self) {
        self.run("local_refresh", json!({}));
    }

    pub fn remove(self, track: &Track) {
        let (id, title) = (track.id.clone(), track.title.clone());
        spawn_forever(async move {
            match bridge::invoke::<_, usize>("local_remove", &json!({ "ids": [id] })).await {
                Ok(_) => self.toasts.show(
                    format!("\"{title}\" saiu da biblioteca. O arquivo continua no computador."),
                    Kind::Info,
                ),
                Err(e) => self.toasts.show(e.message, Kind::Error),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_agree_in_number() {
        let r = Report {
            added: 1,
            failed: 2,
            ..Report::default()
        };
        let (text, kind) = summary(r);
        assert_eq!(
            text,
            "1 música na biblioteca, 2 músicas sem suporte ou com defeito."
        );
        assert!(matches!(kind, Kind::Success));
        assert_eq!(summary(Report::default()).0, "Nada novo por aqui.");
    }
}
