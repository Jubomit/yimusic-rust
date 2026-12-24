use std::collections::HashSet;

use serde_json::{json, Value};
use yimusic_types::{
    ArtistData, ArtistRef, HomeData, LibraryData, PlaylistCard, PlaylistData, Section, Track,
};

use super::parse::{
    dedupe_cards, dedupe_tracks, is_channel_id, pick_thumb, playlist_card, responsive_track_fb,
    runs, strip_vl, text, two_row_track, Fallback,
};
use super::playlist_utils::{find_remove_action, group_playlist_items, Entry};
use super::{Client, InnertubeError};

pub const HOME_MAX_PAGES: usize = 8;
pub const LIBRARY_MAX_PAGES: usize = 10;
pub const PLAYLIST_MAX_TRACKS: usize = 1500;
pub const PLAYLIST_MAX_PAGES: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum Continuation {
    Query(String),
    Body(String),
}

pub fn continuation_of(container: &Value) -> Option<Continuation> {
    if let Some(t) = container
        .pointer("/continuations/0/nextContinuationData/continuation")
        .and_then(Value::as_str)
    {
        return Some(Continuation::Query(t.to_owned()));
    }
    let items = container
        .get("contents")
        .or_else(|| container.get("items"))
        .and_then(Value::as_array)?;
    items
        .last()?
        .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
        .and_then(Value::as_str)
        .map(|t| Continuation::Body(t.to_owned()))
}

pub async fn fetch_continuation(
    client: &Client,
    c: &Continuation,
) -> Result<Value, InnertubeError> {
    match c {
        Continuation::Query(t) => {
            let enc = urlencode(t);
            client
                .post(
                    &format!("browse?ctoken={enc}&continuation={enc}&type=next"),
                    json!({}),
                )
                .await
        }
        Continuation::Body(t) => client.post("browse", json!({ "continuation": t })).await,
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn continuation_items(page: &Value) -> (Vec<Value>, Value) {
    if let Some(items) = page
        .pointer("/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems")
        .and_then(Value::as_array)
    {
        let container = json!({ "contents": items });
        return (items.clone(), container);
    }
    if let Some(Value::Object(cc)) = page.get("continuationContents") {
        if let Some((_, inner)) = cc.iter().next() {
            let items = inner
                .get("contents")
                .or_else(|| inner.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            return (items, inner.clone());
        }
    }
    (Vec::new(), Value::Null)
}

fn single_column_section_list(res: &Value) -> Option<&Value> {
    res.pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
}

fn shelf_title(shelf: &Value) -> String {
    shelf
        .get("header")
        .and_then(|h| h.as_object())
        .and_then(|h| h.values().next())
        .and_then(|h| h.get("title"))
        .map(text)
        .or_else(|| shelf.get("title").map(text))
        .unwrap_or_default()
}

fn shelf_section(shelf: &Value, fb: &Fallback) -> Section {
    let items = shelf
        .get("contents")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut tracks = Vec::new();
    let mut cards = Vec::new();
    for item in items {
        if let Some(it) = item.get("musicTwoRowItemRenderer") {
            match two_row_track(it, fb) {
                Some(t) => tracks.push(t),
                None => cards.extend(playlist_card(it)),
            }
        } else if let Some(it) = item.get("musicResponsiveListItemRenderer") {
            match responsive_track_fb(it, None, fb) {
                Some(t) => tracks.push(t),
                None => cards.extend(playlist_card(it)),
            }
        }
    }
    Section {
        title: shelf_title(shelf),
        tracks: dedupe_tracks(tracks),
        playlists: dedupe_cards(cards),
    }
}

fn shelves(contents: &[Value]) -> impl Iterator<Item = &Value> {
    contents.iter().filter_map(|s| {
        s.get("musicCarouselShelfRenderer")
            .or_else(|| s.get("musicImmersiveCarouselShelfRenderer"))
            .or_else(|| s.get("musicShelfRenderer"))
    })
}

pub fn home_sections(pages: &[Vec<Value>]) -> Vec<Section> {
    pages
        .iter()
        .flat_map(|contents| {
            shelves(contents)
                .map(|s| shelf_section(s, &Fallback::default()))
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.title.is_empty() && (!s.tracks.is_empty() || !s.playlists.is_empty()))
        .collect()
}

pub async fn home(client: &Client) -> Result<HomeData, InnertubeError> {
    let res = client
        .post("browse", json!({ "browseId": "FEmusic_home" }))
        .await?;
    let list = single_column_section_list(&res).ok_or(InnertubeError::Parse)?;
    let mut pages = vec![list
        .get("contents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()];
    let mut next = continuation_of(list);
    for _ in 0..HOME_MAX_PAGES {
        let Some(c) = next.take() else { break };
        match fetch_continuation(client, &c).await {
            Ok(page) => {
                let (items, container) = continuation_items(&page);
                pages.push(items);
                next = continuation_of(&container);
            }
            Err(e) => {
                tracing::warn!("continuação da Início falhou: {e}");
                break;
            }
        }
    }
    Ok(HomeData {
        sections: home_sections(&pages),
    })
}

fn library_cards(items: &[Value]) -> Vec<PlaylistCard> {
    items
        .iter()
        .filter_map(|i| {
            i.get("musicTwoRowItemRenderer")
                .or_else(|| i.get("musicResponsiveListItemRenderer"))
        })
        .filter_map(playlist_card)
        .collect()
}

pub async fn library(client: &Client) -> Result<LibraryData, InnertubeError> {
    if !client.has_cookie() {
        return Err(InnertubeError::NeedsCookie);
    }
    let res = client
        .post("browse", json!({ "browseId": "FEmusic_library_landing" }))
        .await?;
    let list = single_column_section_list(&res).ok_or(InnertubeError::Parse)?;
    let sections = list
        .get("contents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let grid = sections.iter().find_map(|s| {
        s.get("gridRenderer")
            .or_else(|| s.get("musicShelfRenderer"))
    });
    let Some(grid) = grid else {
        return if client.ytcfg().await?.logged_in {
            Ok(LibraryData::default())
        } else {
            Err(InnertubeError::GuestLibrary)
        };
    };
    let mut cards = library_cards(
        grid.get("items")
            .or_else(|| grid.get("contents"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    let mut next = continuation_of(grid);
    for _ in 0..LIBRARY_MAX_PAGES {
        let Some(c) = next.take() else { break };
        match fetch_continuation(client, &c).await {
            Ok(page) => {
                let (items, container) = continuation_items(&page);
                cards.extend(library_cards(&items));
                next = continuation_of(&container);
            }
            Err(e) => {
                tracing::warn!("continuação da biblioteca falhou: {e}");
                break;
            }
        }
    }
    Ok(LibraryData {
        playlists: dedupe_cards(cards),
    })
}

fn page_header(res: &Value) -> Option<&Value> {
    let first = res.pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0")?;
    first
        .pointer("/musicEditablePlaylistDetailHeaderRenderer/header/musicResponsiveHeaderRenderer")
        .or_else(|| first.get("musicResponsiveHeaderRenderer"))
        .or_else(|| res.pointer("/header/musicDetailHeaderRenderer"))
}

fn header_fields(h: Option<&Value>) -> (String, String, String) {
    let Some(h) = h else {
        return ("Playlist".into(), String::new(), String::new());
    };
    let name = h
        .get("title")
        .map(text)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Playlist".into());
    let description = h
        .pointer("/description/musicDescriptionShelfRenderer/description")
        .map(text)
        .or_else(|| h.get("description").map(text))
        .filter(|d| !d.is_empty())
        .or_else(|| h.get("subtitle").map(text))
        .unwrap_or_default();
    let cover = pick_thumb(h.get("thumbnail").unwrap_or(&Value::Null));
    (name, description, cover)
}

fn playlist_shelf(res: &Value) -> Option<&Value> {
    res.pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicPlaylistShelfRenderer")
        .or_else(|| res.pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents/0/musicShelfRenderer"))
}

/// SYN-7: a primeira página da playlist só vira "vazia" quando a estrutura
/// da página existe e não há prateleira, ou a prateleira tem `contents: []`.
/// Página sem a estrutura esperada, ou prateleira com itens que não são
/// faixas, é erro de parsing (antes virava playlist vazia e o sync gravava).
fn checked_playlist_shelf(res: &Value) -> Result<Option<&Value>, InnertubeError> {
    match playlist_shelf(res) {
        Some(shelf) if shelf.get("contents").is_none() && shelf.get("emptyState").is_some() => {
            Ok(None)
        }
        Some(shelf) => {
            // `contents` tem de ser lista; cada item, faixa ou marcador de
            // continuação. Renderer desconhecido no meio também é erro.
            let items = shelf
                .get("contents")
                .and_then(Value::as_array)
                .ok_or(InnertubeError::Parse)?;
            let known = |i: &Value| {
                i.get("musicResponsiveListItemRenderer").is_some()
                    || i.get("continuationItemRenderer").is_some()
            };
            if !items.iter().all(known) {
                return Err(InnertubeError::Parse);
            }
            Ok(Some(shelf))
        }
        None if res
            .pointer(
                "/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents",
            )
            .is_some_and(Value::is_array) =>
        {
            Ok(None)
        }
        None => Err(InnertubeError::Parse),
    }
}

fn entries_of(items: &[Value], fb: &Fallback, playlist_id: Option<&str>) -> Vec<Entry> {
    items
        .iter()
        .filter_map(|i| i.get("musicResponsiveListItemRenderer"))
        .filter_map(|it| {
            let track = responsive_track_fb(it, None, fb)?;
            let remove = it
                .get("menu")
                .and_then(|menu| find_remove_action(menu, playlist_id, &track.id));
            let added_secs = it
                .pointer("/playlistItemData/voteSortValue")
                .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()));
            Some(Entry {
                track,
                set_video_id: remove.map(|r| r.set_video_id),
                added_secs,
            })
        })
        .collect()
}

pub fn valid_playlist_id(id: &str) -> Option<String> {
    let pid = strip_vl(id);
    (pid.len() >= 2
        && pid.len() <= 64
        && pid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then(|| pid.to_owned())
}

async fn read_entries(
    client: &Client,
    pid: &str,
) -> Result<(Value, Vec<Entry>, bool, String), InnertubeError> {
    let res = client
        .post("browse", json!({ "browseId": format!("VL{pid}") }))
        .await?;
    let (_, _, cover) = header_fields(page_header(&res));
    let fb = Fallback {
        cover: cover.clone(),
        ..Fallback::default()
    };
    let shelf = checked_playlist_shelf(&res)?;
    let mut entries = shelf
        .and_then(|s| s.get("contents"))
        .and_then(Value::as_array)
        .map(|items| entries_of(items, &fb, Some(pid)))
        .unwrap_or_default();
    let mut next = shelf.and_then(continuation_of);
    let unique = |e: &[Entry]| {
        e.iter()
            .map(|x| x.track.id.as_str())
            .collect::<HashSet<_>>()
            .len()
    };
    let mut pages = 0;
    while let Some(c) = next.take() {
        if unique(&entries) >= PLAYLIST_MAX_TRACKS || pages >= PLAYLIST_MAX_PAGES {
            next = Some(c);
            break;
        }
        pages += 1;
        match fetch_continuation(client, &c).await {
            Ok(page) => {
                let (items, container) = continuation_items(&page);
                entries.extend(entries_of(&items, &fb, Some(pid)));
                next = continuation_of(&container);
            }
            Err(e) => {
                tracing::warn!("continuação da playlist falhou: {e}");
                next = Some(c);
                break;
            }
        }
    }
    Ok((res, entries, next.is_none(), cover))
}

pub async fn playlist(
    client: &Client,
    id: &str,
    hidden: &HashSet<String>,
) -> Result<PlaylistData, InnertubeError> {
    let pid = valid_playlist_id(id).ok_or(InnertubeError::Invalid)?;
    let (res, mut entries, complete, cover) = read_entries(client, &pid).await?;
    let (name, description, _) = header_fields(page_header(&res));
    let header_editable = entries.is_empty() && {
        let s = res
            .pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0")
            .map(Value::to_string)
            .unwrap_or_default();
        s.contains("deletePlaylist")
            || s.contains("playlistEdit")
            || s.contains("ACTION_SET_PLAYLIST")
    };
    let user_pl = pid.starts_with("PL");
    let editable = user_pl && (entries.iter().any(|e| e.set_video_id.is_some()) || header_editable);
    entries.retain(|e| e.set_video_id.as_ref().is_none_or(|s| !hidden.contains(s)));
    let (tracks, duplicates) = group_playlist_items(&entries, user_pl);
    Ok(PlaylistData {
        id: pid,
        name,
        description,
        cover,
        tracks,
        duplicates,
        editable,
        complete,
    })
}

pub async fn album(client: &Client, browse_id: &str) -> Result<PlaylistData, InnertubeError> {
    let res = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    Ok(album_from(&res, browse_id))
}

pub fn album_from(res: &Value, browse_id: &str) -> PlaylistData {
    let header = page_header(res);
    let (name, description, cover) = header_fields(header);
    let strap = header
        .and_then(|h| h.get("straplineTextOne"))
        .unwrap_or(&Value::Null);
    let artists: Vec<ArtistRef> = runs(strap)
        .iter()
        .filter_map(|r| {
            let name = r.get("text").and_then(Value::as_str)?.trim().to_owned();
            let id = r
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .unwrap_or("");
            (!name.is_empty() && is_channel_id(id)).then(|| ArtistRef {
                name,
                id: id.to_owned(),
            })
        })
        .collect();
    let artist = if artists.is_empty() {
        text(strap)
    } else {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let fb = Fallback {
        cover: cover.clone(),
        album: name.clone(),
        artist,
        artists,
    };
    let tracks = playlist_shelf(res)
        .and_then(|s| s.get("contents"))
        .and_then(Value::as_array)
        .map(|items| {
            entries_of(items, &fb, None)
                .into_iter()
                .map(|e| e.track)
                .collect()
        })
        .unwrap_or_default();
    PlaylistData {
        id: browse_id.to_owned(),
        name,
        description,
        cover,
        tracks: dedupe_tracks(tracks),
        complete: true,
        ..PlaylistData::default()
    }
}

fn own(mut t: Track, name: &str, id: &str) -> Track {
    if t.artists.is_empty() {
        if t.artist == "Artista desconhecido" {
            t.artist = name.to_owned();
        }
        t.artists = vec![ArtistRef {
            name: name.to_owned(),
            id: id.to_owned(),
        }];
    }
    t
}

pub async fn artist(client: &Client, channel_id: &str) -> Result<ArtistData, InnertubeError> {
    if !is_channel_id(channel_id) {
        return Err(InnertubeError::Invalid);
    }
    let res = client
        .post("browse", json!({ "browseId": channel_id }))
        .await?;
    let (mut out, songs_browse_id) = artist_from(&res, channel_id);
    if let Some(bid) = songs_browse_id {
        match playlist(client, &bid, &HashSet::new()).await {
            Ok(p) if p.tracks.len() >= out.tracks.len() => {
                out.tracks = p
                    .tracks
                    .into_iter()
                    .map(|t| own(t, &out.name, channel_id))
                    .collect();
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("músicas do artista (ver tudo) falharam: {e}"),
        }
    }
    Ok(out)
}

pub fn artist_from(res: &Value, channel_id: &str) -> (ArtistData, Option<String>) {
    let h = res
        .get("header")
        .and_then(Value::as_object)
        .and_then(|o| o.values().next())
        .unwrap_or(&Value::Null);
    let name = h
        .get("title")
        .map(text)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Artista".into());
    let description = h.get("description").map(text).unwrap_or_default();
    let cover = pick_thumb(h.get("thumbnail").unwrap_or(&Value::Null));
    let mut out = ArtistData {
        id: channel_id.to_owned(),
        name: name.clone(),
        description,
        cover,
        ..ArtistData::default()
    };
    let fb = Fallback {
        artist: name.clone(),
        ..Fallback::default()
    };
    let mut songs_browse_id = None;
    let contents = single_column_section_list(res)
        .and_then(|l| l.get("contents"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for s in &contents {
        if let Some(shelf) = s.get("musicShelfRenderer") {
            if !out.tracks.is_empty() {
                continue;
            }
            out.tracks = shelf_section(shelf, &fb)
                .tracks
                .into_iter()
                .map(|t| own(t, &name, channel_id))
                .collect();
            songs_browse_id = shelf
                .pointer("/bottomEndpoint/browseEndpoint/browseId")
                .or_else(|| {
                    shelf.pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
                })
                .and_then(Value::as_str)
                .map(str::to_owned);
        } else if let Some(shelf) = s.get("musicCarouselShelfRenderer") {
            let mut sec = shelf_section(shelf, &fb);
            sec.tracks = sec
                .tracks
                .into_iter()
                .map(|t| own(t, &name, channel_id))
                .collect();
            if !sec.title.is_empty() && (!sec.tracks.is_empty() || !sec.playlists.is_empty()) {
                out.sections.push(sec);
            }
        }
    }
    (out, songs_browse_id)
}

pub fn playlist_first_page(res: &Value) -> (String, Vec<Track>, Option<Continuation>) {
    let (name, _, cover) = header_fields(page_header(res));
    let fb = Fallback {
        cover,
        ..Fallback::default()
    };
    let shelf = playlist_shelf(res);
    let entries = shelf
        .and_then(|s| s.get("contents"))
        .and_then(Value::as_array)
        .map(|i| entries_of(i, &fb, None))
        .unwrap_or_default();
    (
        name,
        entries.into_iter().map(|e| e.track).collect(),
        shelf.and_then(continuation_of),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_page_parse_failure_is_an_error_not_an_empty_playlist() {
        let base = |secondary: Value| json!({ "contents": { "twoColumnBrowseResultsRenderer": { "secondaryContents": secondary } } });
        // Estrutura presente, sem prateleira: playlist vazia legítima.
        let empty = base(json!({ "sectionListRenderer": { "contents": [] } }));
        assert!(matches!(checked_playlist_shelf(&empty), Ok(None)));
        // Prateleira com contents vazio: vazia legítima.
        let shelf_empty = base(json!({ "sectionListRenderer": { "contents": [
            { "musicPlaylistShelfRenderer": { "contents": [] } }
        ] } }));
        assert!(matches!(checked_playlist_shelf(&shelf_empty), Ok(Some(_))));
        let empty_state = base(json!({ "sectionListRenderer": { "contents": [
            { "musicPlaylistShelfRenderer": { "emptyState": { "messageRenderer": {} } } }
        ] } }));
        assert!(matches!(checked_playlist_shelf(&empty_state), Ok(None)));
        // Itens que não são faixas: formato mudou, é erro.
        let unknown = base(json!({ "sectionListRenderer": { "contents": [
            { "musicPlaylistShelfRenderer": { "contents": [ { "novoRenderer": {} } ] } }
        ] } }));
        assert!(matches!(
            checked_playlist_shelf(&unknown),
            Err(InnertubeError::Parse)
        ));
        // Review #29: contents ausente/nulo, item desconhecido misturado com
        // faixa e sectionListRenderer nulo também são erro.
        for bad in [
            base(json!({ "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": {} }
            ] } })),
            base(json!({ "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": { "contents": null } }
            ] } })),
            base(json!({ "sectionListRenderer": { "contents": [
                { "musicPlaylistShelfRenderer": { "contents": [
                    { "musicResponsiveListItemRenderer": {} },
                    { "novoRenderer": {} }
                ] } }
            ] } })),
            base(json!({ "sectionListRenderer": null })),
        ] {
            assert!(
                matches!(checked_playlist_shelf(&bad), Err(InnertubeError::Parse)),
                "{bad}"
            );
        }
        // Página sem a estrutura esperada: erro.
        assert!(matches!(
            checked_playlist_shelf(&json!({})),
            Err(InnertubeError::Parse)
        ));
    }

    #[test]
    fn continuation_formats() {
        let old =
            json!({ "continuations": [{ "nextContinuationData": { "continuation": "abc%3D" } }] });
        assert_eq!(
            continuation_of(&old),
            Some(Continuation::Query("abc%3D".into()))
        );
        let new = json!({ "contents": [{ "x": 1 }, { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "T" } } } }] });
        assert_eq!(continuation_of(&new), Some(Continuation::Body("T".into())));
        assert_eq!(continuation_of(&json!({ "contents": [] })), None);
        assert_eq!(urlencode("a=b/c%"), "a%3Db%2Fc%25");
    }

    #[test]
    fn playlist_ids() {
        assert_eq!(valid_playlist_id("VLPLabc").as_deref(), Some("PLabc"));
        assert_eq!(valid_playlist_id("LM").as_deref(), Some("LM"));
        assert_eq!(valid_playlist_id("../x"), None);
        assert_eq!(valid_playlist_id("x"), None);
    }
}
