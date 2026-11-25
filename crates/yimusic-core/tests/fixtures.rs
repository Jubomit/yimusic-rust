use serde_json::Value;
use yimusic_core::innertube::{next, pages, parse, search};

fn fx(name: &str) -> Value {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
        .unwrap()
}

fn assert_track_ok(t: &yimusic_types::Track) {
    assert!(parse::is_video_id(&t.id), "id {}", t.id);
    assert!(
        !t.title.is_empty() && t.title != "Sem título",
        "título de {}",
        t.id
    );
    assert!(!t.artist.is_empty(), "artista de {}", t.id);
    assert!(t.cover.starts_with("https://"), "capa de {}", t.id);
    assert!(t.kind == "song" || t.kind == "video");
}

#[test]
fn search_songs_videos_playlists_artists() {
    let (s, v, p, a, all) = (
        fx("s-songs.json"),
        fx("s-videos.json"),
        fx("s-pl.json"),
        fx("s-ar.json"),
        fx("s-all.json"),
    );
    let r = search::build_result(
        "artista",
        Some(&s),
        Some(&v),
        Some(&p),
        Some(&a),
        Some(&all),
    );
    assert!(r.tracks.len() >= 10);
    r.tracks.iter().for_each(assert_track_ok);
    let songs: Vec<_> = r.tracks.iter().filter(|t| t.kind == "song").collect();
    assert!(songs
        .iter()
        .any(|t| t.artist.contains("Artista") && t.duration > 0.0 && !t.album.is_empty()));
    assert!(r.videos.iter().all(|t| t.kind == "video"));
    assert!(
        !r.playlists.is_empty()
            && r.playlists
                .iter()
                .all(|c| c.kind == "playlist" && !c.id.starts_with("VL"))
    );
    assert!(r
        .artists
        .iter()
        .any(|x| x.name.starts_with("Artista") && parse::is_channel_id(&x.id)));
    assert!(r.corrected_query.is_empty());
    let ids: std::collections::HashSet<_> = r.tracks.iter().map(|t| &t.id).collect();
    assert_eq!(ids.len(), r.tracks.len(), "faixa repetida");
}

#[test]
fn search_typo_reads_corrected_query_and_shelf_after_it() {
    let typo = fx("s-typo.json");
    assert!(!search::corrected_query(&typo).is_empty());
    assert!(
        !search::shelf_items(&typo).is_empty(),
        "MusicShelf depois do ShowingResultsFor"
    );
}

#[test]
fn malformed_json_never_panics() {
    for v in [
        Value::Null,
        serde_json::json!({}),
        serde_json::json!({"contents": 1}),
        serde_json::json!([1, 2]),
    ] {
        let r = search::build_result("x", Some(&v), Some(&v), Some(&v), Some(&v), Some(&v));
        assert!(r.tracks.is_empty());
        assert!(pages::album_from(&v, "MPREb_x").tracks.is_empty());
        assert!(pages::artist_from(&v, "UCaaaaaaaaaaaaaaaaaaaaaa")
            .0
            .tracks
            .is_empty());
        assert!(pages::playlist_first_page(&v).1.is_empty());
        assert!(pages::home_sections(&[vec![v.clone()]]).is_empty());
    }
}

#[test]
fn album_gets_artist_and_cover_from_header() {
    let al = pages::album_from(&fx("album.json"), "MPREb_aaaaaaaaaaa");
    assert!(!al.name.is_empty());
    assert!(!al.tracks.is_empty());
    for t in &al.tracks {
        assert_track_ok(t);
        assert_eq!(t.album, al.name);
        assert!(t.duration > 0.0);
    }
}

#[test]
fn artist_page_tracks_sections_and_see_all() {
    let (a, see_all) = pages::artist_from(&fx("artist.json"), "UCaaaaaaaaaaaaaaaaaaaaaa");
    assert!(a.name.starts_with("Artista"));
    assert!(a.cover.starts_with("https://") && !a.description.is_empty());
    assert!(!a.tracks.is_empty());
    a.tracks.iter().for_each(assert_track_ok);
    assert!(a.tracks.iter().all(|t| !t.artists.is_empty()));
    assert!(a.sections.len() >= 3);
    assert!(a.sections.iter().any(|s| !s.playlists.is_empty()));
    assert!(see_all.is_some_and(|id| id.starts_with("VL")));
}

#[test]
fn public_playlist_first_page() {
    let (name, tracks, _cont) = pages::playlist_first_page(&fx("playlist-public.json"));
    assert!(!name.is_empty() && name != "Playlist");
    assert!(!tracks.is_empty());
    tracks.iter().for_each(assert_track_ok);
}

#[test]
fn up_next_radio_tracks() {
    let res = fx("next.json");
    let p = res
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer")
        .unwrap();
    let tracks = next::panel_tracks(p);
    assert!(tracks.len() >= 5);
    tracks.iter().for_each(assert_track_ok);
    assert!(tracks
        .iter()
        .any(|t| !t.album.is_empty() && t.duration > 0.0));
}
