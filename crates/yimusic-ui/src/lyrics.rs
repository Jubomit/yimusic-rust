use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use yimusic_types::{
    containment, is_local_id, is_track_id, store_keys, LyricLine, LyricsData, StoreSetArgs,
};

use crate::bridge;
use crate::state::{is_hex_color, Player};

pub const OFFSET_STEP: f64 = 0.25;
const OFFSET_LIMIT: f64 = 10.0;
const OFFSET_MAX: usize = 300;
pub const FONT_MIN: f64 = 12.0;
pub const FONT_MAX: f64 = 48.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricsState {
    pub id: String,
    pub lines: Rc<Vec<LyricLine>>,
    pub synced: bool,
    pub loading: bool,
}

pub fn active_index(lines: &[LyricLine], synced: bool, time: f64) -> Option<usize> {
    if !synced {
        return None;
    }
    lines.iter().rposition(|l| time >= l.time)
}

pub fn parse_offsets(v: Option<&Value>) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = v
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                // CORE-04: versões antigas gravavam o offset como string.
                .filter_map(|(k, v)| {
                    let n = v
                        .as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))?;
                    Some((k.clone(), n))
                })
                .filter(|(k, v)| {
                    is_track_id(k) && v.is_finite() && *v != 0.0 && v.abs() <= OFFSET_LIMIT
                })
                .collect()
        })
        .unwrap_or_default();
    let excess = out.len().saturating_sub(OFFSET_MAX);
    out.drain(..excess);
    out
}

pub fn set_offset(list: &mut Vec<(String, f64)>, id: &str, value: f64) {
    if !is_track_id(id) {
        return;
    }
    let v = (value.clamp(-OFFSET_LIMIT, OFFSET_LIMIT) * 100.0).round() / 100.0;
    list.retain(|(k, _)| k != id);
    if v != 0.0 {
        list.push((id.to_owned(), v));
    }
    let excess = list.len().saturating_sub(OFFSET_MAX);
    list.drain(..excess);
}

pub fn format_offset(v: f64) -> String {
    if v == 0.0 {
        return "0 s".into();
    }
    let sign = if v > 0.0 { "+" } else { "−" };
    format!("{sign}{} s", format!("{:.2}", v.abs()).replace('.', ","))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoverColor {
    color: String,
    secondary_color: String,
}

impl Player {
    pub fn load_lyrics_prefs(mut self, state: &Map<String, Value>) {
        self.lyric_offsets
            .set(parse_offsets(state.get(store_keys::LYRICS_OFFSETS)));
        if let Some(v) = state
            .get(store_keys::PREFS)
            .and_then(|p| p.get("lyricsFontSize"))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            self.lyrics_font.set(v.clamp(FONT_MIN, FONT_MAX).round());
        }
    }

    pub fn lyric_offset(&self, id: &str) -> f64 {
        self.lyric_offsets
            .read()
            .iter()
            .find(|(k, _)| k == id)
            .map_or(0.0, |(_, v)| *v)
    }

    pub fn change_lyric_offset(&self, id: &str, value: f64) {
        let mut sig = self.lyric_offsets;
        set_offset(&mut sig.write(), id, value);
        let map: Map<String, Value> = sig
            .peek()
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        spawn_forever(async move {
            let args = StoreSetArgs {
                key: store_keys::LYRICS_OFFSETS.into(),
                value: Value::Object(map),
            };
            let _ = bridge::invoke::<_, ()>("store_set", &args).await;
        });
    }

    pub fn set_lyrics_font(&self, px: f64) {
        let mut sig = self.lyrics_font;
        sig.set(px.clamp(FONT_MIN, FONT_MAX).round());
        self.save_prefs();
    }

    fn local_lyrics(self, id: String) {
        let mut lyrics = self.lyrics;
        lyrics.set(LyricsState {
            id: id.clone(),
            loading: true,
            ..LyricsState::default()
        });
        spawn_forever(async move {
            let found =
                bridge::invoke::<_, Option<LyricsData>>("local_lyrics", &json!({ "id": id }))
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default();
            if lyrics.peek().id == id {
                lyrics.set(LyricsState {
                    id,
                    lines: Rc::new(found.lines),
                    synced: found.synced,
                    loading: false,
                });
            }
        });
    }

    pub fn track_changed(self) {
        let track = self.current.peek().clone();
        let mut lyrics = self.lyrics;
        if track.id.is_empty() || !*self.account_ok.peek() {
            lyrics.set(LyricsState::default());
            return;
        }
        if is_local_id(&track.id) {
            self.local_lyrics(track.id);
            return;
        }
        if containment::LOCAL_ONLY {
            lyrics.set(LyricsState {
                id: track.id,
                ..LyricsState::default()
            });
            return;
        }
        lyrics.set(LyricsState {
            id: track.id.clone(),
            loading: true,
            ..LyricsState::default()
        });
        let t = track.clone();
        spawn_forever(async move {
            let args = json!({ "id": t.id, "title": t.title, "artist": t.artist, "album": t.album, "duration": t.duration });
            let cached =
                bridge::invoke::<_, Option<LyricsData>>("downloads_lyrics", &json!({ "id": t.id }))
                    .await
                    .ok()
                    .flatten()
                    .filter(|d| !d.lines.is_empty());
            let res = match cached {
                Some(d) => d,
                None => bridge::invoke::<_, LyricsData>("ytm_lyrics", &args)
                    .await
                    .unwrap_or_default(),
            };
            if lyrics.peek().id == t.id {
                lyrics.set(LyricsState {
                    id: t.id.clone(),
                    lines: Rc::new(res.lines),
                    synced: res.synced,
                    loading: false,
                });
            }
        });
        if is_hex_color(&track.color) {
            return;
        }
        if track.cover.is_empty() {
            return;
        }
        let mut current = self.current;
        spawn_forever(async move {
            let Ok(c) =
                bridge::invoke::<_, CoverColor>("ytm_cover_color", &json!({ "url": track.cover }))
                    .await
            else {
                return;
            };
            if c.color.is_empty() {
                return;
            }
            let same = {
                let cur = current.peek();
                cur.id == track.id && cur.cover == track.cover
            };
            if same {
                let mut w = current.write();
                w.color = c.color;
                w.secondary_color = c.secondary_color;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(t: f64) -> LyricLine {
        LyricLine {
            time: t,
            text: String::new(),
        }
    }

    #[test]
    fn active_line() {
        let lines = [l(5.0), l(10.0), l(20.0)];
        assert_eq!(active_index(&lines, true, 2.0), None);
        assert_eq!(active_index(&lines, true, 10.0), Some(1));
        assert_eq!(active_index(&lines, true, 99.0), Some(2));
        assert_eq!(active_index(&lines, false, 99.0), None);
    }

    #[test]
    fn offsets() {
        let parsed = parse_offsets(Some(
            &json!({ "aaaaaaaaaaa": 0.5, "bad": 1, "bbbbbbbbbbb": 0, "ccccccccccc": 11, "ddddddddddd": -2 }),
        ));
        assert_eq!(parsed.len(), 2);
        // CORE-04: string numérica (versão antiga) é aceita; lixo não.
        let legacy = parse_offsets(Some(
            &json!({ "aaaaaaaaaaa": "0.5", "bbbbbbbbbbb": " -1.25 ", "ccccccccccc": "abc" }),
        ));
        assert_eq!(
            legacy,
            vec![
                ("aaaaaaaaaaa".to_owned(), 0.5),
                ("bbbbbbbbbbb".to_owned(), -1.25)
            ]
        );
        let mut list = parsed;
        set_offset(&mut list, "aaaaaaaaaaa", 0.7549);
        assert_eq!(list.last(), Some(&("aaaaaaaaaaa".to_owned(), 0.75)));
        set_offset(&mut list, "aaaaaaaaaaa", 0.0);
        assert!(!list.iter().any(|(k, _)| k == "aaaaaaaaaaa"));
        set_offset(&mut list, "eeeeeeeeeee", 50.0);
        assert_eq!(list.last().unwrap().1, 10.0);
        set_offset(&mut list, "x", 1.0);
        assert_eq!(list.len(), 2);
        assert_eq!(format_offset(0.0), "0 s");
        assert_eq!(format_offset(0.25), "+0,25 s");
        assert_eq!(format_offset(-1.5), "−1,50 s");
    }
}
