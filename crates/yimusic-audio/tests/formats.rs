use std::path::PathBuf;

use yimusic_audio::decode::Source;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn read_all(mut s: Source) -> Vec<f32> {
    let (mut all, mut buf) = (Vec::new(), Vec::new());
    while s.read(&mut buf).unwrap() {
        all.extend(buf.iter().step_by(2));
    }
    all
}

const FORMATS: [&str; 6] = [
    "tone.mp3",
    "tone.flac",
    "tone.m4a",
    "tone.ogg",
    "tone.opus",
    "tone.webm",
];

fn fit(samples: &[f32], rate: f64, at: usize) -> (f64, f64) {
    let (mut s, mut c) = (0f64, 0f64);
    let n = samples.len() as f64;
    for (i, v) in samples.iter().enumerate() {
        let w = std::f64::consts::TAU * 440.0 * (at + i) as f64 / rate;
        s += f64::from(*v) * w.sin();
        c += f64::from(*v) * w.cos();
    }
    let amp = 2.0 * (s * s + c * c).sqrt() / n;
    (amp, c.atan2(s))
}

#[test]
fn every_format_has_exact_length_and_phase() {
    for name in FORMATS {
        let s = Source::open(&fixture(name), 0.0).unwrap();
        let rate = f64::from(s.rate);
        let frames = s.frames;
        let all = read_all(s);
        let secs = all.len() as f64 / rate;
        println!(
            "{name}: {} quadros, declarado {frames:?}, {secs:.5} s",
            all.len()
        );
        assert!((secs - 3.0).abs() < 0.002, "{name}: {secs}");
        let mid = all.len() / 2;
        let (amp, phase) = fit(&all[mid..mid + rate as usize / 2], rate, mid);
        println!("  amp {amp:.3} fase {phase:.4}");
        assert!((0.3..0.4).contains(&amp), "{name}: amplitude {amp}");
        assert!(phase.abs() < 0.03, "{name}: fase {phase}");
    }
}

#[test]
fn seeking_lands_on_the_requested_sample() {
    for name in FORMATS {
        for at in [0.1, 1.0, 1.7321, 2.5] {
            let s = Source::open(&fixture(name), at).unwrap();
            let rate = f64::from(s.rate);
            let all = read_all(s);
            let secs = all.len() as f64 / rate;
            assert!((secs - (3.0 - at)).abs() < 0.003, "{name}@{at}: {secs}");
            let start = (at * rate).round() as usize;
            let (amp, phase) = fit(&all[..rate as usize / 4], rate, start);
            assert!((0.3..0.4).contains(&amp), "{name}@{at}: amplitude {amp}");
            assert!(phase.abs() < 0.05, "{name}@{at}: fase {phase}");
        }
    }
}

#[test]
fn bad_files_fail_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["mp3", "flac", "m4a", "ogg", "opus", "webm", "wav"] {
        let path = dir.path().join(format!("ruim.{ext}"));
        std::fs::write(&path, vec![0x5a; 4096]).unwrap();
        assert!(Source::open(&path, 0.0).is_err(), "{ext}");
        std::fs::write(&path, b"").unwrap();
        assert!(Source::open(&path, 0.0).is_err(), "{ext} vazio");
    }
    assert!(Source::open(&dir.path().join("nada.mp3"), 0.0).is_err());
    for name in FORMATS {
        let mut data = std::fs::read(fixture(name)).unwrap();
        let mid = data.len() / 2;
        for b in &mut data[mid..mid + 400] {
            *b = 0xff;
        }
        let path = dir.path().join(name);
        std::fs::write(&path, &data).unwrap();
        if let Ok(mut s) = Source::open(&path, 0.0) {
            let mut buf = Vec::new();
            while let Ok(true) = s.read(&mut buf) {}
        }
    }
}

#[test]
fn tags_are_read_from_every_container() {
    for name in ["tagged.mp3", "tagged.flac", "tagged.m4a", "tagged.opus"] {
        let t = yimusic_audio::decode::tags(&fixture(name)).unwrap();
        assert_eq!(t.title, "Maré Alta", "{name}");
        assert_eq!(t.artist, "Coral do Porto", "{name}");
        assert_eq!(
            (t.album.as_str(), t.genre.as_str()),
            ("Costa", "Samba"),
            "{name}"
        );
        assert!((t.duration - 0.5).abs() < 0.01, "{name}: {}", t.duration);
        if name != "tagged.opus" {
            let picture = t.picture.expect(name);
            assert!(picture.starts_with(b"\x89PNG"), "{name}");
        }
        if name == "tagged.flac" || name == "tagged.mp3" {
            assert_eq!(t.gain, Some(-3.2), "{name}");
        }
        if name == "tagged.flac" || name == "tagged.m4a" {
            assert_eq!(t.lyrics, "A maré subiu", "{name}");
        }
    }
}
