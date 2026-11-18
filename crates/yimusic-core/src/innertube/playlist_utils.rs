use std::collections::HashMap;

use serde_json::{json, Value};
use yimusic_types::Track;

use super::parse::is_video_id;

pub fn is_set_video_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoveAction {
    pub set_video_id: String,
    pub removed_video_id: Option<String>,
}

pub fn find_remove_action(v: &Value) -> Option<RemoveAction> {
    fn walk(v: &Value, depth: usize) -> Option<RemoveAction> {
        if depth > 12 {
            return None;
        }
        match v {
            Value::Array(list) => list.iter().find_map(|x| walk(x, depth + 1)),
            Value::Object(map) => {
                if map.get("action").and_then(Value::as_str) == Some("ACTION_REMOVE_VIDEO") {
                    let set = map.get("setVideoId").and_then(Value::as_str).unwrap_or("");
                    if is_set_video_id(set) {
                        let removed = map
                            .get("removedVideoId")
                            .and_then(Value::as_str)
                            .filter(|id| is_video_id(id))
                            .map(str::to_owned);
                        return Some(RemoveAction {
                            set_video_id: set.to_owned(),
                            removed_video_id: removed,
                        });
                    }
                }
                map.values().find_map(|x| walk(x, depth + 1))
            }
            _ => None,
        }
    }
    walk(v, 0)
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub track: Track,
    pub set_video_id: Option<String>,
    pub added_secs: Option<f64>,
}

pub fn group_playlist_items(entries: &[Entry], with_added_at: bool) -> (Vec<Track>, u32) {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, (Track, Option<f64>)> = HashMap::new();
    for e in entries {
        if e.track.id.is_empty() {
            continue;
        }
        let slot = by_id.entry(e.track.id.clone()).or_insert_with(|| {
            order.push(e.track.id.clone());
            let mut t = e.track.clone();
            t.set_video_ids.clear();
            (t, None)
        });
        if let Some(s) = &e.set_video_id {
            slot.0.set_video_ids.push(s.clone());
        }
        if let Some(secs) = e.added_secs {
            slot.1 = Some(slot.1.map_or(secs, |m: f64| m.max(secs)));
        }
    }
    let mut duplicates = 0;
    let tracks = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .map(|(mut t, added)| {
            let copies = t.set_video_ids.len().max(1) as u32;
            duplicates += copies - 1;
            t.copies = Some(copies);
            if with_added_at {
                t.added_at = added.map(|s| s * 1000.0);
            }
            t
        })
        .collect();
    (tracks, duplicates)
}

pub fn version_ids(group: &[String], video_id: &str) -> Vec<String> {
    let ids: Vec<&String> = group.iter().filter(|id| is_video_id(id)).collect();
    if !ids.iter().any(|id| *id == video_id) {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if id != video_id && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Duplicate<'a> {
    Exact(&'a Track),
    Version(&'a Track),
}

pub fn find_duplicate<'a>(
    tracks: &'a [Track],
    video_id: &str,
    versions: &[String],
) -> Option<Duplicate<'a>> {
    if let Some(t) = tracks.iter().find(|t| t.id == video_id) {
        return Some(Duplicate::Exact(t));
    }
    tracks
        .iter()
        .find(|t| versions.contains(&t.id))
        .map(Duplicate::Version)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditResult {
    Ok,
    Failed,
    Unknown,
}

pub fn interpret_edit_response(data: Option<&Value>) -> EditResult {
    match data.and_then(|d| d.get("status")).and_then(Value::as_str) {
        Some("STATUS_SUCCEEDED") => EditResult::Ok,
        Some("STATUS_FAILED") => EditResult::Failed,
        _ if data.is_none() => EditResult::Failed,
        _ => EditResult::Unknown,
    }
}

pub fn set_video_id_from_add_response(data: &Value, video_id: &str) -> Option<String> {
    data.get("playlistEditResults")?
        .as_array()?
        .iter()
        .find_map(|r| {
            let added = r.get("playlistEditVideoAddedResultData")?;
            let set = added.get("setVideoId")?.as_str()?;
            (added.get("videoId")?.as_str()? == video_id && is_set_video_id(set))
                .then(|| set.to_owned())
        })
}

pub fn build_move_before(new_set_video_id: &str, old_set_video_id: &str) -> Value {
    json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": new_set_video_id, "movedSetVideoIdSuccessor": old_set_video_id })
}

pub fn build_remove(set_video_id: &str, video_id: &str) -> Value {
    json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": set_video_id, "removedVideoId": video_id })
}

pub fn copies_to_remove(set_ids: &[String], added: &HashMap<String, f64>) -> Vec<String> {
    if set_ids.len() < 2 {
        return Vec::new();
    }
    let times: Option<Vec<f64>> = set_ids.iter().map(|s| added.get(s).copied()).collect();
    let keep = match times {
        Some(t) => {
            let min_i = t
                .iter()
                .enumerate()
                .fold(0, |best, (i, v)| if *v < t[best] { i } else { best });
            &set_ids[min_i]
        }
        None => &set_ids[0],
    };
    set_ids.iter().filter(|s| *s != keep).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "BSTsnWoslP4";
    const V: &str = "fJ9rUzIMcZQ";
    const B: &str = "dQw4w9WgXcQ";

    fn track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: "X".into(),
            ..Track::default()
        }
    }

    fn entry(id: &str, set: Option<&str>, secs: Option<f64>) -> Entry {
        Entry {
            track: track(id, id),
            set_video_id: set.map(str::to_owned),
            added_secs: secs,
        }
    }

    #[test]
    fn remove_action_from_menu() {
        let payloads = json!([
            { "videoId": A },
            { "playlistId": "PLx", "actions": [{ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "56B44F6D10557CC6", "removedVideoId": A }] }
        ]);
        assert_eq!(
            find_remove_action(&payloads),
            Some(RemoveAction {
                set_video_id: "56B44F6D10557CC6".into(),
                removed_video_id: Some(A.into())
            })
        );
        assert_eq!(
            find_remove_action(&json!([{ "videoId": A }, null, "x"])),
            None
        );
        assert_eq!(
            find_remove_action(
                &json!([{ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "a b<script>" }])
            ),
            None
        );
        let mut deep = json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "S1" });
        for _ in 0..50 {
            deep = json!({ "x": deep });
        }
        assert_eq!(find_remove_action(&deep), None);
    }

    #[test]
    fn groups_copies_in_order() {
        let (tracks, dups) = group_playlist_items(
            &[
                entry(A, Some("S1"), Some(10.0)),
                entry(B, Some("S2"), None),
                entry(A, Some("S3"), Some(30.0)),
                entry(A, Some("S4"), Some(20.0)),
            ],
            true,
        );
        let got: Vec<(&str, u32, Vec<&str>)> = tracks
            .iter()
            .map(|t| {
                (
                    t.id.as_str(),
                    t.copies.unwrap(),
                    t.set_video_ids.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![(A, 3, vec!["S1", "S3", "S4"]), (B, 1, vec!["S2"])]
        );
        assert_eq!(dups, 2);
        assert_eq!(tracks[0].added_at, Some(30_000.0));
        let (tracks, dups) =
            group_playlist_items(&[entry(A, None, None), entry(A, None, None)], false);
        assert_eq!((tracks.len(), tracks[0].copies, dups), (1, Some(1), 0));
        assert_eq!(group_playlist_items(&[], false).0.len(), 0);
    }

    #[test]
    fn versions_from_up_next_group() {
        let g = vec![A.to_owned(), V.to_owned()];
        assert_eq!(version_ids(&g, A), vec![V.to_owned()]);
        assert_eq!(version_ids(&g, V), vec![A.to_owned()]);
        assert!(version_ids(&g, B).is_empty());
        assert!(version_ids(&[A.to_owned()], A).is_empty());
        assert!(version_ids(&[A.to_owned(), "curto".to_owned()], A).is_empty());
    }

    #[test]
    fn duplicates() {
        let list = vec![track(A, "Bohemian Rhapsody"), track(B, B)];
        assert!(matches!(
            find_duplicate(&list, A, &[]),
            Some(Duplicate::Exact(_))
        ));
        assert!(
            matches!(find_duplicate(&list, V, &[A.to_owned()]), Some(Duplicate::Version(t)) if t.title == "Bohemian Rhapsody")
        );
        assert_eq!(find_duplicate(&list, V, &[]), None);
        assert_eq!(find_duplicate(&list, "zzzzzzzzzzz", &[V.to_owned()]), None);
        assert_eq!(find_duplicate(&[track(A, "Intro")], B, &[]), None);
    }

    #[test]
    fn edit_response() {
        let ok = json!({ "status": "STATUS_SUCCEEDED", "frameworkUpdates": { "renderers": ["confirmDialogRenderer"] } });
        assert_eq!(interpret_edit_response(Some(&ok)), EditResult::Ok);
        let failed =
            json!({ "status": "STATUS_FAILED", "actions": [{ "runAttestationCommand": {} }] });
        assert_eq!(interpret_edit_response(Some(&failed)), EditResult::Failed);
        assert_eq!(
            interpret_edit_response(Some(&json!({}))),
            EditResult::Unknown
        );
        assert_eq!(interpret_edit_response(None), EditResult::Failed);
    }

    #[test]
    fn set_video_id_rules() {
        assert!(is_set_video_id("56B44F6D10557CC6"));
        for bad in ["", "a b", &"x".repeat(65), "../x"] {
            assert!(!is_set_video_id(bad), "{bad}");
        }
    }

    #[test]
    fn copies_keep_oldest() {
        let t: HashMap<String, f64> = [
            ("NOVA", 1792569999.0),
            ("ORIG", 1792560000.0),
            ("MEIO", 1792565000.0),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(copies_to_remove(&s(&["NOVA", "ORIG"]), &t), s(&["NOVA"]));
        assert_eq!(
            copies_to_remove(&s(&["ORIG", "MEIO", "NOVA"]), &t),
            s(&["MEIO", "NOVA"])
        );
        let partial: HashMap<String, f64> = [("S2".to_owned(), 1.0)].into();
        assert_eq!(
            copies_to_remove(&s(&["S1", "S2", "S3"]), &partial),
            s(&["S2", "S3"])
        );
        assert!(copies_to_remove(&s(&["S1"]), &HashMap::new()).is_empty());
    }

    #[test]
    fn add_response_set_video_id() {
        let data = json!({ "status": "STATUS_SUCCEEDED", "playlistEditResults": [
            { "playlistEditVideoAddedResultData": { "videoId": B, "setVideoId": "AAA111" } },
            { "playlistEditVideoAddedResultData": { "videoId": A, "setVideoId": "BBB222" } }
        ]});
        assert_eq!(
            set_video_id_from_add_response(&data, A).as_deref(),
            Some("BBB222")
        );
        assert_eq!(set_video_id_from_add_response(&data, V), None);
        assert_eq!(
            set_video_id_from_add_response(&json!({ "playlistEditResults": "x" }), A),
            None
        );
        let bad = json!({ "playlistEditResults": [{ "playlistEditVideoAddedResultData": { "videoId": A, "setVideoId": "a b" } }] });
        assert_eq!(set_video_id_from_add_response(&bad, A), None);
    }

    #[test]
    fn replace_actions() {
        assert_eq!(
            build_move_before("NEW", "OLD"),
            json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": "NEW", "movedSetVideoIdSuccessor": "OLD" })
        );
        assert_eq!(
            build_remove("OLD", A),
            json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "OLD", "removedVideoId": A })
        );
    }
}
