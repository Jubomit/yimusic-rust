use std::collections::HashSet;

use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;
use yimusic_types::{SearchResult, Track};

use super::parse::{
    self, artist_card, dedupe_cards, dedupe_tracks, is_channel_id, parse_clock, playlist_card,
    responsive_track, runs, text, two_row_track, Fallback,
};
use super::{Client, InnertubeError};

pub const FILTER_SONG: &str = "EgWKAQIIAQ==";
pub const FILTER_VIDEO: &str = "EgWKAQIQAQ==";
pub const FILTER_PLAYLIST: &str = "EgWKAQIoAQ==";
pub const FILTER_ARTIST: &str = "EgWKAQIgAQ==";

pub fn normalize_query(s: &str) -> String {
    let stripped: String = s
        .nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    stripped
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn query_tokens(s: &str) -> Vec<String> {
    normalize_query(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn rank_search_tracks(
    query: &str,
    songs: &[Track],
    videos: &[Track],
    top: Option<&Track>,
    corrected: &str,
) -> Vec<Track> {
    let term = if corrected.is_empty() {
        query
    } else {
        corrected
    };
    let wanted: HashSet<String> = [normalize_query(query), normalize_query(term)].into();
    let exact = videos
        .iter()
        .filter(|t| wanted.contains(&normalize_query(&t.title)));
    let tokens = query_tokens(term);
    let matches_all = |t: &&Track| {
        let have: HashSet<String> = query_tokens(&format!("{} {}", t.title, t.artist))
            .into_iter()
            .collect();
        tokens.iter().all(|w| have.contains(w))
    };
    let strong: Vec<&Track> = if tokens.len() >= 3 {
        songs.iter().chain(videos).filter(matches_all).collect()
    } else {
        Vec::new()
    };
    let best = top.map(|t| {
        songs
            .iter()
            .chain(videos)
            .find(|x| x.id == t.id)
            .unwrap_or(t)
    });
    let ordered = exact
        .chain(strong)
        .chain(best)
        .chain(songs)
        .chain(videos)
        .cloned()
        .collect();
    dedupe_tracks(ordered)
}

pub fn video_id_from_query(query: &str) -> Option<String> {
    let q = query.trim();
    if parse::is_video_id(q) {
        let looks_id = q
            .bytes()
            .any(|b| b.is_ascii_digit() || b == b'_' || b == b'-')
            && q.bytes().any(|b| b.is_ascii_uppercase())
            && q.bytes().any(|b| b.is_ascii_lowercase());
        return looks_id.then(|| q.to_owned());
    }
    let with_scheme = if q.to_ascii_lowercase().starts_with("http://")
        || q.to_ascii_lowercase().starts_with("https://")
    {
        q.to_owned()
    } else {
        format!("https://{q}")
    };
    let url = reqwest::Url::parse(&with_scheme).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if ![
        "youtube.com",
        "www.youtube.com",
        "m.youtube.com",
        "music.youtube.com",
        "youtu.be",
    ]
    .contains(&host.as_str())
    {
        return None;
    }
    let id = if host == "youtu.be" {
        url.path_segments()
            .and_then(|mut s| s.next())
            .unwrap_or("")
            .to_owned()
    } else if url.path() == "/watch" {
        url.query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    } else {
        let mut seg = url.path_segments().into_iter().flatten();
        match (seg.next(), seg.next()) {
            (Some("shorts" | "embed" | "live"), Some(id)) => id.to_owned(),
            _ => String::new(),
        }
    };
    parse::is_video_id(&id).then_some(id)
}

fn sections(res: &Value) -> &[Value] {
    res.pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn shelf_items(res: &Value) -> Vec<&Value> {
    sections(res)
        .iter()
        .find_map(|s| {
            s.pointer("/musicShelfRenderer/contents")
                .and_then(Value::as_array)
        })
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.get("musicResponsiveListItemRenderer"))
                .collect()
        })
        .unwrap_or_default()
}

pub fn corrected_query(res: &Value) -> String {
    sections(res)
        .iter()
        .filter_map(|s| {
            s.pointer("/itemSectionRenderer/contents")
                .and_then(Value::as_array)
        })
        .flatten()
        .find_map(|i| i.pointer("/showingResultsForRenderer/correctedQuery"))
        .map(|q| text(q).trim().chars().take(200).collect())
        .unwrap_or_default()
}

pub fn card_track(res: &Value) -> Option<Track> {
    let card = sections(res)
        .iter()
        .find_map(|s| s.get("musicCardShelfRenderer"))?;
    let id =
        parse::str_at(card, "/onTap/watchEndpoint/videoId").filter(|id| parse::is_video_id(id))?;
    let subtitle = card.get("subtitle").unwrap_or(&Value::Null);
    let artists: Vec<yimusic_types::ArtistRef> = runs(subtitle)
        .iter()
        .filter_map(|r| {
            let (bid, _) = parse::browse_target(r)?;
            is_channel_id(bid).then(|| yimusic_types::ArtistRef {
                name: r
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                id: bid.to_owned(),
            })
        })
        .collect();
    let sub_text = text(subtitle);
    let parts: Vec<&str> = sub_text.split(" • ").collect();
    let kind = if matches!(
        parts.first().map(|p| p.to_lowercase()).as_deref(),
        Some("vídeo" | "video")
    ) {
        "video"
    } else {
        "song"
    };
    let duration = parts
        .iter()
        .map(|p| parse_clock(p))
        .find(|d| *d > 0.0)
        .unwrap_or(0.0);
    let artist = if artists.is_empty() {
        parts.get(1).map(|s| s.to_string()).unwrap_or_default()
    } else {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (color, secondary_color) = parse::color_from_id(id);
    let cover = parse::pick_thumb(card.get("thumbnail").unwrap_or(&Value::Null));
    Some(Track {
        id: id.to_owned(),
        title: card
            .get("title")
            .map(text)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Sem título".into()),
        artist: if artist.is_empty() {
            "Artista desconhecido".into()
        } else {
            artist
        },
        artists,
        kind: kind.into(),
        duration,
        cover: if cover.is_empty() {
            format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
        } else {
            cover
        },
        color,
        secondary_color,
        ..Track::default()
    })
}

pub fn build_result(
    query: &str,
    songs: Option<&Value>,
    videos: Option<&Value>,
    playlists: Option<&Value>,
    artists: Option<&Value>,
    all: Option<&Value>,
) -> SearchResult {
    let tracks_of = |res: Option<&Value>, hint: Option<&str>| -> Vec<Track> {
        res.map(|r| {
            shelf_items(r)
                .into_iter()
                .filter_map(|i| responsive_track(i, hint))
                .collect()
        })
        .unwrap_or_default()
    };
    let song_tracks = tracks_of(songs, Some("song"));
    let video_tracks = tracks_of(videos, Some("video"));
    let top = all.and_then(card_track);
    let corrected = [songs, videos, all]
        .into_iter()
        .flatten()
        .map(corrected_query)
        .find(|c| !c.is_empty())
        .unwrap_or_default();
    let mut seen_artists = HashSet::new();
    let artist_cards = artists
        .map(|r| {
            shelf_items(r)
                .into_iter()
                .filter_map(artist_card)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|a| seen_artists.insert(a.name.clone()))
        .take(12)
        .collect();
    SearchResult {
        tracks: rank_search_tracks(query, &song_tracks, &video_tracks, top.as_ref(), &corrected),
        playlists: dedupe_cards(
            playlists
                .map(|r| {
                    shelf_items(r)
                        .into_iter()
                        .filter_map(playlist_card)
                        .collect()
                })
                .unwrap_or_default(),
        ),
        videos: dedupe_tracks(video_tracks),
        artists: artist_cards,
        corrected_query: corrected,
        from_link: false,
    }
}

fn tracks_of(res: Option<&Value>, hint: Option<&str>) -> Vec<Track> {
    res.map(|r| {
        shelf_items(r)
            .into_iter()
            .filter_map(|i| responsive_track_fb_hint(i, hint))
            .collect()
    })
    .unwrap_or_default()
}

fn responsive_track_fb_hint(i: &Value, hint: Option<&str>) -> Option<Track> {
    responsive_track(i, hint)
}

/// Resultado a partir de uma única resposta sem filtro (`search`): top card,
/// shelf de faixas e carrosséis de playlists/artistas. SYn-09 evita os cinco
/// POSTs paralelos; filtros só são pedidos para categorias vazias.
pub fn result_from_all(query: &str, res: &Value) -> SearchResult {
    let top = card_track(res);
    let mut tracks = tracks_of(Some(res), None);
    let mut playlists = Vec::new();
    let mut artists = Vec::new();
    let fb = Fallback::default();
    for section in sections(res) {
        let Some(carousel) = section
            .get("musicCarouselShelfRenderer")
            .or_else(|| section.get("musicImmersiveCarouselShelfRenderer"))
        else {
            continue;
        };
        let items = carousel
            .get("contents")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for item in items {
            let node = item
                .get("musicTwoRowItemRenderer")
                .or_else(|| item.get("musicResponsiveListItemRenderer"));
            let Some(node) = node else { continue };
            if let Some(track) = two_row_track(node, &fb).or_else(|| responsive_track(node, None)) {
                tracks.push(track);
            } else if let Some(card) = playlist_card(node) {
                playlists.push(card);
            } else if let Some(artist) = artist_card(node) {
                artists.push(artist);
            }
        }
    }
    let corrected = corrected_query(res);
    let mut seen_artists = HashSet::new();
    SearchResult {
        tracks: rank_search_tracks(query, &tracks, &[], top.as_ref(), &corrected),
        playlists: dedupe_cards(playlists),
        videos: Vec::new(),
        artists: artists
            .into_iter()
            .filter(|a| seen_artists.insert(a.name.clone()))
            .take(12)
            .collect(),
        corrected_query: corrected,
        from_link: false,
    }
}

fn tracks_from_filter(res: &Value, hint: &str) -> Vec<Track> {
    tracks_of(Some(res), Some(hint))
}

fn merge_songs(
    query: &str,
    songs: Vec<Track>,
    found: Vec<Track>,
    videos: &[Track],
    corrected: &str,
) -> Vec<Track> {
    let known = songs.len() + found.len();
    let mut list = songs;
    list.extend(found);
    let extra = if known == 0 { videos } else { &[] };
    rank_search_tracks(query, &list, extra, None, corrected)
}

pub async fn search(client: &Client, query: &str) -> Result<SearchResult, InnertubeError> {
    let q: String = query.trim().chars().take(200).collect();
    if q.is_empty() {
        return Ok(SearchResult::default());
    }
    if let Some(id) = video_id_from_query(&q) {
        let tracks = super::next::track_from_link(client, &id)
            .await
            .into_iter()
            .collect();
        return Ok(SearchResult {
            tracks,
            from_link: true,
            ..SearchResult::default()
        });
    }
    client.ytcfg().await?;
    let filtered = |wanted: bool, params: &'static str| {
        let q = q.as_str();
        async move {
            if !wanted {
                return None;
            }
            client
                .post("search", json!({ "query": q, "params": params }))
                .await
                .ok()
        }
    };
    let (all, songs) = tokio::join!(
        client.post("search", json!({ "query": q })),
        filtered(true, FILTER_SONG)
    );
    let all = all?;
    let mut result = result_from_all(&q, &all);
    let songs = songs.map(|r| tracks_from_filter(&r, "song"));
    let (videos, playlists, artists) = tokio::join!(
        filtered(result.videos.is_empty(), FILTER_VIDEO),
        filtered(result.playlists.is_empty(), FILTER_PLAYLIST),
        filtered(result.artists.is_empty(), FILTER_ARTIST)
    );
    if let Some(res) = videos {
        result.videos = dedupe_tracks(tracks_from_filter(&res, "video"));
    }
    if let Some(res) = playlists {
        result.playlists = dedupe_cards(
            shelf_items(&res)
                .into_iter()
                .filter_map(playlist_card)
                .collect(),
        );
    }
    if let Some(res) = artists {
        result.artists = shelf_items(&res)
            .into_iter()
            .filter_map(artist_card)
            .take(12)
            .collect();
    }
    let found = std::mem::take(&mut result.tracks);
    result.tracks = merge_songs(
        &q,
        songs.unwrap_or_default(),
        found,
        &result.videos,
        &result.corrected_query,
    );
    if result.tracks.is_empty()
        && result.videos.is_empty()
        && result.playlists.is_empty()
        && result.artists.is_empty()
    {
        return Err(InnertubeError::Parse);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            ..Track::default()
        }
    }

    #[test]
    fn the_original_song_beats_the_top_card() {
        let songs = vec![
            track("aaaaaaaaaaa", "Get Lucky (feat. Pharrell)", "Daft Punk"),
            track("bbbbbbbbbbb", "Instant Crush", "Daft Punk"),
        ];
        let card = vec![track("ccccccccccc", "Got Lucky", "Outro Artista")];
        let out = merge_songs("daft punk get lucky", songs, card.clone(), &[], "");
        let ids: Vec<&str> = out.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"]);
        assert_eq!(merge_songs("x", Vec::new(), card, &[], "").len(), 1);
    }

    #[test]
    fn normalize_and_tokens() {
        assert_eq!(normalize_query("  Ação   ÇÃO "), "acao cao");
        assert_eq!(
            query_tokens("Hello Eazy-E Remix (Full version)"),
            ["hello", "eazy", "e", "remix", "full", "version"]
        );
        assert!(query_tokens("|||").is_empty());
    }

    #[test]
    fn exact_video_first_then_strong_then_songs() {
        let songs = vec![
            track("s1", "Outra", "X"),
            track("s2", "Minha Ultima Carta", "D.Y.A"),
        ];
        let videos = vec![
            track("v1", "Arima Kousei | Minha Ultima Carta | D.Y.A", "D.Y.A"),
            track("v2", "hello", "Y"),
        ];
        let r = rank_search_tracks("minha ultima carta", &songs, &videos, None, "");
        let ids: Vec<&str> = r.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["s2", "v1", "s1", "v2"]);
        let r = rank_search_tracks("Hello", &songs, &videos, None, "");
        assert_eq!(r[0].id, "v2");
    }

    #[test]
    fn short_query_keeps_songs_first_and_top_after_text() {
        let songs = vec![track("s1", "Blinding Lights", "The Weeknd")];
        let videos = vec![track("v1", "Blinding Lights (Cover)", "Bongo")];
        let top = track("v1", "Blinding Lights (Cover)", "Bongo");
        let r = rank_search_tracks("blinding lights", &songs, &videos, Some(&top), "");
        assert_eq!(
            r.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["v1", "s1"]
        );
    }

    #[test]
    fn corrected_query_replaces_term() {
        let songs = vec![
            track("s1", "Nada", "A"),
            track("s2", "Arima Kousei Minha Última Carta", "D.Y.A"),
        ];
        let r = rank_search_tracks(
            "arima kousey minha utima carta",
            &songs,
            &[],
            None,
            "arima kousei minha última carta",
        );
        assert_eq!(r[0].id, "s2");
    }

    #[test]
    fn single_request_result_extracts_top_card() {
        let res = json!({
            "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": {
                "content": { "sectionListRenderer": { "contents": [
                    { "musicCardShelfRenderer": {
                        "onTap": { "watchEndpoint": { "videoId": "dQw4w9WgXcQ" } },
                        "title": { "runs": [{ "text": "Never Gonna Give You Up" }] },
                        "subtitle": { "runs": [{ "text": "Rick Astley" }] }
                    } }
                ] } }
            } }] } }
        });
        let r = result_from_all("never gonna", &res);
        assert_eq!(r.tracks[0].id, "dQw4w9WgXcQ");
        assert!(!r.from_link);
    }

    #[test]
    fn links() {
        assert_eq!(
            video_id_from_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            video_id_from_query("music.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            video_id_from_query("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            video_id_from_query("https://youtube.com/shorts/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            video_id_from_query("dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(video_id_from_query("imagination"), None);
        assert_eq!(
            video_id_from_query("https://evil.com/watch?v=dQw4w9WgXcQ"),
            None
        );
        assert_eq!(
            video_id_from_query("https://youtube.com/watch?v=curto"),
            None
        );
        assert_eq!(video_id_from_query("daft punk"), None);
    }
}
