use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use yimusic_audio::{Config, Engine, Event, Setting, Song, State};

fn song(token: u64, name: &str, at: f64) -> Song {
    Song {
        token,
        id: name.into(),
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
        at,
        gain: None,
        loudness: Some(-14.0),
    }
}

fn start() -> (Engine, Receiver<Event>) {
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let config = Config {
        muted: true,
        null: true,
    };
    let engine = Engine::new(config, move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    (engine, rx)
}

fn wait(rx: &Receiver<Event>, what: &str, mut ok: impl FnMut(&Event) -> bool) -> Event {
    let end = Instant::now() + Duration::from_secs(8);
    while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if ok(&e) {
            return e;
        }
    }
    panic!("não chegou: {what}");
}

fn state(rx: &Receiver<Event>, what: &str, ok: impl Fn(&State) -> bool) -> State {
    match wait(rx, what, |e| matches!(e, Event::State(s) if ok(s))) {
        Event::State(s) => s,
        _ => unreachable!(),
    }
}

#[test]
fn plays_advances_and_ends() {
    let (e, rx) = start();
    e.load(song(1, "tone.flac", 2.0), true);
    e.stage(Some(song(2, "tone.mp3", 2.2)));
    let s = state(&rx, "tocando", |s| s.playing && s.position > 2.1);
    assert!((s.duration - 3.0).abs() < 0.01);
    wait(&rx, "troca", |e| {
        matches!(e, Event::Advanced { token: 2, .. })
    });
    let s = state(&rx, "fim", |s| s.ended);
    assert_eq!((s.token, s.playing), (2, false));
    assert!((s.position - 3.0).abs() < 0.05);
}

#[test]
fn every_speed_advances_and_ends() {
    let cases = [0.5, 0.75, 1.25, 1.5, 2.0]
        .into_iter()
        .flat_map(|rate| [(rate, false), (rate, true)]);
    std::thread::scope(|scope| {
        for (rate, keep) in cases {
            scope.spawn(move || {
                let (e, rx) = start();
                e.set(Setting::Rate(rate));
                e.set(Setting::KeepPitch(keep));
                e.load(song(1, "tone.flac", 2.5), true);
                e.stage(Some(song(2, "tone.mp3", 2.5)));
                wait(&rx, &format!("troca em {rate} {keep}"), |e| {
                    matches!(e, Event::Advanced { token: 2, .. })
                });
                state(&rx, &format!("fim em {rate} {keep}"), |s| s.ended);
            });
        }
    });
}

#[test]
fn fifty_seeks_land_on_the_last() {
    let (e, rx) = start();
    e.load(song(1, "tone.webm", 0.0), true);
    state(&rx, "tocando", |s| s.playing && s.position > 0.05);
    for i in 0..50 {
        e.seek(f64::from(i % 10) * 0.2);
    }
    e.seek(1.5);
    e.pause();
    let s = state(&rx, "pausado", |s| !s.playing && !s.buffering);
    assert!((1.4..1.9).contains(&s.position), "{}", s.position);
}

#[test]
fn broken_file_reports_and_the_next_load_recovers() {
    let (e, rx) = start();
    e.load(song(1, "nao-existe.mp3", 0.0), true);
    let s = state(&rx, "erro", |s| !s.error.is_empty());
    assert_eq!(s.error, "arquivo não encontrado");
    assert!(!s.playing);
    e.load(song(2, "tone.m4a", 0.0), true);
    state(&rx, "tocando", |s| s.token == 2 && s.position > 0.1);
}

#[test]
fn a_repaired_file_plays_again_after_a_seek() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.flac");
    let (e, rx) = start();
    let mut broken = song(1, "tone.flac", 0.0);
    let good = std::mem::replace(&mut broken.path, path.clone());
    e.load(broken, true);
    state(&rx, "erro", |s| !s.error.is_empty());
    std::fs::copy(good, &path).unwrap();
    e.seek(1.0);
    e.play();
    state(&rx, "tocando", |s| {
        s.playing && s.error.is_empty() && s.position > 1.1
    });
}

#[test]
fn seeking_follows_a_moved_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("antes"), dir.path().join("depois"));
    for d in [&old, &new] {
        std::fs::create_dir(d).unwrap();
        std::fs::copy(song(1, "tone.flac", 0.0).path, d.join("tone.flac")).unwrap();
    }
    let (e, rx) = start();
    let mut s = song(1, "tone.flac", 0.0);
    s.path = old.join("tone.flac");
    e.load(s, true);
    state(&rx, "tocando", |s| s.playing && s.position > 0.3);
    e.relocate(&old, &new);
    std::fs::remove_dir_all(&old).unwrap();
    e.seek(2.0);
    let s = state(&rx, "depois da mudança", |s| s.position > 2.1);
    assert!(s.error.is_empty());
}

#[test]
fn sleep_timer_pauses() {
    let (e, rx) = start();
    e.load(song(1, "tone.flac", 0.0), true);
    e.sleep(Some(Duration::from_millis(400)));
    wait(&rx, "timer", |e| *e == Event::Slept);
    state(&rx, "pausado", |s| !s.playing);
}

#[test]
fn measures_loudness_and_sends_spectrum() {
    let (e, rx) = start();
    e.set(Setting::Spectrum(true));
    let mut s = song(1, "tone.flac", 0.0);
    s.loudness = None;
    e.load(s, true);
    let (mut measured, mut bars) = (false, false);
    wait(&rx, "medida e espectro", |e| {
        match e {
            Event::Measured { loudness, .. } => {
                assert!((-14.0..-6.0).contains(loudness), "{loudness}");
                measured = true;
            }
            Event::Spectrum(b) => bars |= b.len() == 32 && b.iter().any(|v| *v > 100),
            _ => {}
        }
        measured && bars
    });
}
