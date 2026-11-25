use std::collections::HashSet;

use serde_json::{json, Value};
use wasm_bindgen::JsCast;
use yimusic_types::{PlaylistCard, PlaylistData, Track};

use crate::bridge;
use crate::toast::{Kind, Toasts};

fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn id_from_line(line: &str) -> Option<&str> {
    for marker in ["watch?v=", "youtu.be/", "shorts/", "embed/", "live/"] {
        if let Some(at) = line.find(marker) {
            let rest = &line[at + marker.len()..];
            let cand = rest.get(..11)?;
            return is_video_id(cand).then_some(cand);
        }
    }
    is_video_id(line).then_some(line)
}

pub fn to_m3u(tracks: &[Track], title: &str) -> String {
    let mut lines = vec!["#EXTM3U".to_owned()];
    if !title.is_empty() {
        lines.push(format!("#PLAYLIST:{title}"));
    }
    for t in tracks {
        let dur = if t.duration.is_finite() {
            (t.duration.round() as i64).max(-1)
        } else {
            -1
        };
        let parts: Vec<&str> = [t.artist.as_str(), t.title.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        let label = if parts.is_empty() {
            "Desconhecida".to_owned()
        } else {
            parts.join(" - ")
        };
        lines.push(format!("#EXTINF:{dur},{label}"));
        lines.push(format!("https://music.youtube.com/watch?v={}", t.id));
    }
    lines.join("\n") + "\n"
}

pub fn parse_m3u(text: &str) -> (String, Vec<String>) {
    let mut title = String::new();
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            if let Some(t) = line.strip_prefix("#PLAYLIST:") {
                title = t.trim().to_owned();
            }
            continue;
        }
        if let Some(id) = id_from_line(line) {
            if seen.insert(id.to_owned()) {
                ids.push(id.to_owned());
            }
        }
    }
    (title, ids)
}

pub fn to_json(tracks: &[Track], title: &str) -> Value {
    json!({
        "version": 1,
        "title": title,
        "tracks": tracks.iter().map(|t| json!({
            "id": t.id,
            "title": t.title,
            "artist": t.artist,
            "duration": if t.duration.is_finite() { json!(t.duration) } else { Value::Null },
        })).collect::<Vec<_>>(),
    })
}

pub fn parse_json(text: &str) -> Result<(String, Vec<String>), serde_json::Error> {
    let data: Value = serde_json::from_str(text)?;
    let (title, tracks) = match &data {
        Value::Array(a) => (String::new(), a.clone()),
        Value::Object(o) => (
            o.get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            o.get("tracks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        ),
        _ => (String::new(), Vec::new()),
    };
    let mut seen = HashSet::new();
    let ids = tracks
        .iter()
        .filter_map(|t| match t {
            Value::String(s) => Some(s.as_str()),
            Value::Object(o) => o
                .get("id")
                .or_else(|| o.get("videoId"))
                .and_then(Value::as_str),
            _ => None,
        })
        .filter(|id| is_video_id(id) && seen.insert(id.to_string()))
        .map(str::to_owned)
        .collect();
    Ok((title, ids))
}

pub fn safe_file_name(title: &str, ext: &str) -> String {
    let stem = yimusic_types::safe_file_stem(title, "playlist");
    format!("{stem}.{ext}")
}

pub fn download_text(filename: &str, text: &str, mime: &str) {
    let parts = js_sys::Array::of1(&text.into());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(&format!("{mime};charset=utf-8"));
    let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts) else {
        return;
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Some(doc) = crate::dom::document() {
        if let Some(a) = doc
            .create_element("a")
            .ok()
            .and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok())
        {
            a.set_href(&url);
            a.set_download(filename);
            if let Some(body) = doc.body() {
                let _ = body.append_child(&a);
                a.click();
                a.remove();
            }
        }
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

pub fn export_tracks(tracks: &[Track], title: &str, as_json: bool, toasts: Toasts) {
    if tracks.is_empty() {
        toasts.show("Nenhuma música para exportar", Kind::Info);
        return;
    }
    if as_json {
        let text = serde_json::to_string_pretty(&to_json(tracks, title)).unwrap_or_default();
        download_text(&safe_file_name(title, "json"), &text, "application/json");
    } else {
        download_text(
            &safe_file_name(title, "m3u8"),
            &to_m3u(tracks, title),
            "audio/x-mpegurl",
        );
    }
    toasts.show(
        format!("Lista exportada ({} músicas)", tracks.len()),
        Kind::Success,
    );
}

pub fn export_playlist(pl: PlaylistCard, as_json: bool, toasts: Toasts) {
    dioxus::prelude::spawn(async move {
        match bridge::invoke::<_, PlaylistData>("ytm_playlist", &json!({ "id": pl.id })).await {
            Ok(data) => export_tracks(&data.tracks, &pl.title, as_json, toasts),
            Err(_) => toasts.show("Não foi possível exportar a lista", Kind::Error),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str, duration: f64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            duration,
            ..Track::default()
        }
    }

    #[test]
    fn m3u_round_trip() {
        let tracks = vec![
            t("aaaaaaaaaaa", "Song", "Band", 61.6),
            t("bbbbbbbbbbb", "", "", f64::NAN),
        ];
        let text = to_m3u(&tracks, "Mix");
        assert!(text.starts_with("#EXTM3U\n#PLAYLIST:Mix\n#EXTINF:62,Band - Song\n"));
        assert!(text.contains("#EXTINF:-1,Desconhecida\n"));
        assert_eq!(
            parse_m3u(&text),
            (
                "Mix".into(),
                vec!["aaaaaaaaaaa".into(), "bbbbbbbbbbb".into()]
            )
        );
    }

    #[test]
    fn m3u_accepts_short_links_loose_ids_and_skips_junk() {
        let text = "https://youtu.be/ccccccccccc?t=3\r\nddddddddddd\nnão é id\nhttps://youtube.com/shorts/ccccccccccc\n";
        assert_eq!(
            parse_m3u(text).1,
            vec!["ccccccccccc".to_owned(), "ddddddddddd".to_owned()]
        );
    }

    #[test]
    fn json_round_trip_and_loose_array() {
        let tracks = vec![t("aaaaaaaaaaa", "Song", "Band", 10.0)];
        let text = to_json(&tracks, "X").to_string();
        assert_eq!(
            parse_json(&text).unwrap(),
            ("X".into(), vec!["aaaaaaaaaaa".into()])
        );
        let loose =
            r#"["eeeeeeeeeee", {"videoId": "fffffffffff"}, {"id": "curto"}, "eeeeeeeeeee"]"#;
        assert_eq!(
            parse_json(loose).unwrap().1,
            vec!["eeeeeeeeeee".to_owned(), "fffffffffff".to_owned()]
        );
        assert!(parse_json("{oops").is_err());
    }

    #[test]
    fn safe_names() {
        assert_eq!(safe_file_name("A/B:C?", "json"), "A B C.json");
        assert_eq!(safe_file_name("  ", "m3u8"), "playlist.m3u8");
        assert_eq!(safe_file_name("nome... ", "json"), "nome.json");
        assert_eq!(safe_file_name("CON", "json"), "playlist.json");
        assert_eq!(safe_file_name("aux.txt", "m3u8"), "playlist.m3u8");
        assert_eq!(safe_file_name("COM9.lrc", "json"), "playlist.json");
        assert_eq!(safe_file_name("lpt10", "json"), "lpt10.json");
        assert_eq!(safe_file_name(&"x".repeat(100), "json").len(), 85);
    }
}
