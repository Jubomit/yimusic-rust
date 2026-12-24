use std::time::Duration;

use yimusic_audio::{devices, Config, Engine, Event, Setting, Song};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        for d in devices() {
            println!(
                "{} {} [{}]",
                if d.is_default { "*" } else { " " },
                d.name,
                d.id
            );
        }
        return;
    };
    let muted = args.next().as_deref() == Some("--mudo");
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let engine = Engine::new(Config { muted, null: false }, move |e| {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(e);
        }
    });
    engine.set(Setting::Volume(0.4));
    engine.load(
        Song {
            token: 1,
            id: path.clone(),
            path: path.into(),
            at: 0.0,
            gain: None,
            loudness: None,
        },
        true,
    );
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(5)) {
        if let Event::State(s) = &e {
            println!("{:6.2} / {:.2} {}", s.position, s.duration, s.error);
            if s.ended || !s.error.is_empty() {
                return;
            }
        } else {
            println!("{e:?}");
        }
    }
}
