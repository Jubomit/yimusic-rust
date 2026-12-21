use std::collections::{HashMap, HashSet};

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

/// Procura a ação de remoção da faixa `video_id` dentro do menu da entrada.
/// A ação só é aceita quando o `playlistId` do payload confere com a playlist
/// aberta (quando conhecido) e o `removedVideoId` é exatamente a faixa lida:
/// menus com "remover de outra playlist" não podem vazar `setVideoId` alheio.
pub fn find_remove_action(
    v: &Value,
    playlist_id: Option<&str>,
    video_id: &str,
) -> Option<RemoveAction> {
    fn plausible_playlist_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }
    fn walk(
        v: &Value,
        playlist_id: Option<&str>,
        video_id: &str,
        depth: usize,
        inherited_owner: Option<&str>,
    ) -> Option<RemoveAction> {
        if depth > 12 {
            return None;
        }
        match v {
            Value::Array(list) => list
                .iter()
                .find_map(|x| walk(x, playlist_id, video_id, depth + 1, inherited_owner)),
            Value::Object(map) => {
                let own_owner = map
                    .get("playlistId")
                    .and_then(Value::as_str)
                    .filter(|id| plausible_playlist_id(id))
                    .or_else(|| {
                        map.get("playlistEditEndpoint")
                            .and_then(|e| e.get("playlistId"))
                            .and_then(Value::as_str)
                            .filter(|id| plausible_playlist_id(id))
                    })
                    .or(inherited_owner);
                if map.get("action").and_then(Value::as_str) == Some("ACTION_REMOVE_VIDEO") {
                    let set = map.get("setVideoId").and_then(Value::as_str).unwrap_or("");
                    let removed = map
                        .get("removedVideoId")
                        .and_then(Value::as_str)
                        .filter(|id| is_video_id(id));
                    let owner_ok = match (playlist_id, own_owner) {
                        (Some(expected), Some(found)) => {
                            found == expected || found.strip_prefix("VL") == Some(expected)
                        }
                        (Some(_), None) => false,
                        (None, _) => true,
                    };
                    if is_set_video_id(set) && removed == Some(video_id) && owner_ok {
                        return Some(RemoveAction {
                            set_video_id: set.to_owned(),
                            removed_video_id: Some(video_id.to_owned()),
                        });
                    }
                }
                map.values()
                    .find_map(|x| walk(x, playlist_id, video_id, depth + 1, own_owner))
            }
            _ => None,
        }
    }
    walk(v, playlist_id, video_id, 0, None)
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedVideo {
    pub set_video_id: String,
    pub video_id: String,
}

pub fn added_video_from_response(data: &Value) -> Option<AddedVideo> {
    data.get("playlistEditResults")?
        .as_array()?
        .iter()
        .find_map(|r| {
            let added = r.get("playlistEditVideoAddedResultData")?;
            let set_video_id = added.get("setVideoId")?.as_str()?;
            let video_id = added.get("videoId")?.as_str()?;
            (is_set_video_id(set_video_id) && is_video_id(video_id)).then(|| AddedVideo {
                set_video_id: set_video_id.to_owned(),
                video_id: video_id.to_owned(),
            })
        })
}

pub fn all_set_ids(tracks: &[Track]) -> HashSet<String> {
    tracks
        .iter()
        .flat_map(|t| t.set_video_ids.iter().cloned())
        .collect()
}

pub fn find_new_set<'a>(
    tracks: &'a [Track],
    video_id: &str,
    versions: &[String],
    before_sets: &HashSet<String>,
) -> Option<(&'a Track, String)> {
    tracks
        .iter()
        .filter(|t| t.id == video_id || versions.contains(&t.id))
        .find_map(|t| {
            t.set_video_ids
                .iter()
                .find(|set| !before_sets.contains(*set))
                .map(|set| (t, set.clone()))
        })
}

pub fn find_set<'a>(tracks: &'a [Track], expected_set: &str) -> Option<(&'a Track, String)> {
    tracks.iter().find_map(|t| {
        t.set_video_ids
            .iter()
            .find(|set| set.as_str() == expected_set)
            .map(|set| (t, set.clone()))
    })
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
            find_remove_action(&payloads, Some("PLx"), A),
            Some(RemoveAction {
                set_video_id: "56B44F6D10557CC6".into(),
                removed_video_id: Some(A.into())
            })
        );
        assert_eq!(
            find_remove_action(&json!([{ "videoId": A }, null, "x"]), None, A),
            None
        );
        assert_eq!(
            find_remove_action(
                &json!([{ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "a b<script>" }]),
                None,
                A
            ),
            None
        );
        let mut deep = json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": "S1", "removedVideoId": A, "playlistId": "PLx" });
        for _ in 0..50 {
            deep = json!({ "x": deep });
        }
        assert_eq!(find_remove_action(&deep, None, A), None);
    }

    #[test]
    fn remove_action_must_match_playlist_and_video() {
        let wrong_video = json!([{
            "action": "ACTION_REMOVE_VIDEO",
            "setVideoId": "S1",
            "removedVideoId": B,
            "playlistId": "PLx"
        }]);
        assert_eq!(find_remove_action(&wrong_video, Some("PLx"), A), None);

        let wrong_playlist = json!([{
            "action": "ACTION_REMOVE_VIDEO",
            "setVideoId": "S1",
            "removedVideoId": A,
            "playlistId": "PLother"
        }]);
        assert_eq!(find_remove_action(&wrong_playlist, Some("PLx"), A), None);
        assert_eq!(
            find_remove_action(&wrong_playlist, None, A).map(|r| r.set_video_id),
            Some("S1".into())
        );

        let nested = json!({ "menu": { "items": [{
            "action": "ACTION_REMOVE_VIDEO",
            "setVideoId": "SAFE",
            "removedVideoId": A,
            "playlistId": "VLPLx"
        }]}});
        assert_eq!(
            find_remove_action(&nested, Some("PLx"), A).map(|r| r.set_video_id),
            Some("SAFE".into())
        );

        let no_owner = json!([{
            "action": "ACTION_REMOVE_VIDEO",
            "setVideoId": "S1",
            "removedVideoId": A
        }]);
        assert_eq!(find_remove_action(&no_owner, Some("PLx"), A), None);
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
    fn add_response_accepts_listed_counterpart() {
        let data = json!({ "status": "STATUS_SUCCEEDED", "playlistEditResults": [
            { "playlistEditVideoAddedResultData": { "videoId": B, "setVideoId": "AAA111" } }
        ]});
        assert_eq!(
            added_video_from_response(&data),
            Some(AddedVideo {
                set_video_id: "AAA111".into(),
                video_id: B.into(),
            })
        );
        let bad = json!({ "playlistEditResults": [
            { "playlistEditVideoAddedResultData": { "videoId": "../x", "setVideoId": "AAA111" } }
        ]});
        assert_eq!(added_video_from_response(&bad), None);
    }

    #[test]
    fn new_set_confirmation_ignores_preexisting_counterpart() {
        let mut tracks = vec![
            Track {
                id: A.into(),
                set_video_ids: vec!["OLD_A".into()],
                ..Track::default()
            },
            Track {
                id: B.into(),
                set_video_ids: vec!["OLD_B".into()],
                ..Track::default()
            },
        ];
        let before = all_set_ids(&tracks);
        let versions = vec![B.to_owned()];
        assert!(find_new_set(&tracks, A, &versions, &before).is_none());

        tracks[1].set_video_ids.push("NEW_B".into());
        let (track, set) = find_new_set(&tracks, A, &versions, &before).unwrap();
        assert_eq!(track.id, B);
        assert_eq!(set, "NEW_B");
        assert_eq!(before.len(), 2);
    }

    #[test]
    fn expected_set_reports_actual_listed_counterpart() {
        let tracks = vec![Track {
            id: A.into(),
            set_video_ids: vec!["OLD".into(), "NEW".into()],
            ..Track::default()
        }];
        let (track, set) = find_set(&tracks, "NEW").unwrap();
        assert_eq!(track.id, A);
        assert_eq!(set, "NEW");
        assert!(find_set(&tracks, "MISSING").is_none());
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
