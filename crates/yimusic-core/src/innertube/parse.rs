use md5::{Digest, Md5};
use serde_json::Value;
use yimusic_types::{ArtistCard, ArtistRef, PlaylistCard, Track};

pub fn text(v: &Value) -> String {
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return s.to_owned();
    }
    v.get("runs")
        .and_then(Value::as_array)
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

pub fn runs(v: &Value) -> &[Value] {
    v.get("runs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn str_at<'a>(v: &'a Value, pointer: &str) -> Option<&'a str> {
    v.pointer(pointer).and_then(Value::as_str)
}

pub fn browse_target(v: &Value) -> Option<(&str, &str)> {
    let be = v.pointer("/navigationEndpoint/browseEndpoint")?;
    let id = be.get("browseId")?.as_str()?;
    let page = str_at(
        be,
        "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
    )
    .unwrap_or("")
    .trim_start_matches("MUSIC_PAGE_TYPE_");
    Some((id, page))
}

pub fn is_channel_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id[2..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn strip_vl(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

pub fn pick_thumb(thumbnails: &Value) -> String {
    let list = thumbnails
        .pointer("/musicThumbnailRenderer/thumbnail/thumbnails")
        .or_else(|| thumbnails.pointer("/thumbnail/thumbnails"))
        .or_else(|| thumbnails.get("thumbnails"))
        .unwrap_or(thumbnails);
    let url = list
        .as_array()
        .and_then(|l| l.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let url = match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_owned(),
    };
    resize_thumb(&url)
}

fn resize_thumb(url: &str) -> String {
    if let Some(pos) = url.rfind("=w") {
        let tail = &url[pos + 2..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        let after = &tail[digits..];
        let h_ok = after.starts_with("-h")
            && after[2..]
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit());
        if digits > 0 && h_ok && !tail.contains('/') {
            return format!("{}=w544-h544-l90-rj", &url[..pos]);
        }
    }
    url.to_owned()
}

pub fn color_from_id(id: &str) -> (String, String) {
    let digest = Md5::digest(id.as_bytes());
    let hue = u32::from(u16::from_be_bytes([digest[0], digest[1]])) % 360;
    (
        format!("hsl({hue}, 85%, 55%)"),
        format!("hsl({}, 75%, 45%)", (hue + 40) % 360),
    )
}

pub fn parse_clock(s: &str) -> f64 {
    let s = s.trim();
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts[0].is_empty()
        || !parts[0].bytes().all(|b| b.is_ascii_digit())
        || parts[1..]
            .iter()
            .any(|p| p.is_empty() || p.len() > 2 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return 0.0;
    }
    parts
        .iter()
        .fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0))
}

fn is_type_label(s: &str) -> bool {
    matches!(
        s.to_lowercase().as_str(),
        "música" | "musica" | "song" | "vídeo" | "video" | "episódio" | "episodio" | "episode"
    )
}

fn looks_like_stat(s: &str) -> bool {
    let l = s.to_lowercase();
    [
        "visualiza",
        "views",
        "reprodu",
        "plays",
        "tocou",
        "ouvintes",
    ]
    .iter()
    .any(|k| l.contains(k))
}

fn flex_column(item: &Value, i: usize) -> Option<&Value> {
    item.pointer(&format!(
        "/flexColumns/{i}/musicResponsiveListItemFlexColumnRenderer/text"
    ))
}

fn item_video_id(it: &Value) -> Option<&str> {
    str_at(it, "/playlistItemData/videoId")
        .or_else(|| {
            flex_column(it, 0)
                .and_then(|c| runs(c).first())
                .and_then(|r| str_at(r, "/navigationEndpoint/watchEndpoint/videoId"))
        })
        .or_else(|| str_at(it, "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .filter(|id| is_video_id(id))
}

fn item_kind(it: &Value, hint: Option<&str>) -> String {
    let mvt = flex_column(it, 0)
        .and_then(|c| runs(c).first())
        .and_then(|r| str_at(r, "/navigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType"));
    match (hint, mvt) {
        (Some(h), _) => h.to_owned(),
        (None, Some("MUSIC_VIDEO_TYPE_ATV")) | (None, None) => "song".into(),
        (None, Some(_)) => "video".into(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct Fallback {
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub album: String,
    pub cover: String,
}

#[allow(clippy::too_many_arguments)]
fn finish_track(
    id: String,
    title: String,
    mut artists: Vec<ArtistRef>,
    flex_name: Option<String>,
    album: String,
    duration: f64,
    cover: String,
    kind: String,
    fb: &Fallback,
) -> Track {
    if artists.is_empty() {
        if !fb.artists.is_empty() {
            artists = fb.artists.clone();
        } else if fb.artist.is_empty() {
            if let Some(name) = flex_name.filter(|n| !n.is_empty()) {
                artists.push(ArtistRef {
                    name,
                    id: String::new(),
                });
            }
        }
    }
    let joined = artists
        .iter()
        .map(|a| a.name.as_str())
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let artist = if !joined.is_empty() {
        joined
    } else if !fb.artist.is_empty() {
        fb.artist.clone()
    } else {
        "Artista desconhecido".into()
    };
    let cover = if !cover.is_empty() {
        cover
    } else if !fb.cover.is_empty() {
        fb.cover.clone()
    } else {
        format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
    };
    let (color, secondary_color) = color_from_id(&id);
    Track {
        kind,
        title: if title.is_empty() {
            "Sem título".into()
        } else {
            title
        },
        artist,
        artists,
        album: if album.is_empty() {
            fb.album.clone()
        } else {
            album
        },
        duration,
        cover,
        color,
        secondary_color,
        id,
        ..Track::default()
    }
}

fn artists_and_album(runs_list: &[Value]) -> (Vec<ArtistRef>, String) {
    let mut artists = Vec::new();
    let mut album = String::new();
    for r in runs_list {
        if let Some((bid, page)) = browse_target(r) {
            let name = r
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            match page {
                "ARTIST" | "USER_CHANNEL" | "LIBRARY_ARTIST" => artists.push(ArtistRef {
                    id: if is_channel_id(bid) {
                        bid.to_owned()
                    } else {
                        String::new()
                    },
                    name,
                }),
                "ALBUM" => album = name,
                _ => {}
            }
        }
    }
    (artists, album)
}

fn flex_artist_name(col_text: &str) -> Option<String> {
    let mut parts = col_text.split(" • ").map(str::trim);
    let mut first = parts.next().unwrap_or("");
    if is_type_label(first) {
        first = parts.next().unwrap_or("");
    }
    (!first.is_empty() && parse_clock(first) == 0.0 && !looks_like_stat(first))
        .then(|| first.chars().take(200).collect())
}

fn watch_kind(watch: Option<&Value>, hint: Option<&str>) -> String {
    if let Some(h) = hint {
        return h.to_owned();
    }
    match watch.and_then(|w| {
        str_at(
            w,
            "/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType",
        )
    }) {
        None | Some("MUSIC_VIDEO_TYPE_ATV") => "song".into(),
        Some(_) => "video".into(),
    }
}

pub fn responsive_track(it: &Value, kind_hint: Option<&str>) -> Option<Track> {
    responsive_track_fb(it, kind_hint, &Fallback::default())
}

pub fn responsive_track_fb(it: &Value, kind_hint: Option<&str>, fb: &Fallback) -> Option<Track> {
    let id = item_video_id(it)?.to_owned();
    let title = flex_column(it, 0).map(text).unwrap_or_default();
    let col1 = flex_column(it, 1);
    let col1_runs = col1.map(runs).unwrap_or(&[]);
    let (artists, mut album) = artists_and_album(col1_runs);
    let flex_name = if artists.is_empty() {
        flex_artist_name(&col1.map(text).unwrap_or_default())
    } else {
        None
    };
    if album.is_empty() {
        if let Some(c) = flex_column(it, 2) {
            if runs(c)
                .first()
                .and_then(browse_target)
                .is_some_and(|(_, p)| p == "ALBUM")
            {
                album = text(c);
            }
        }
    }
    let duration = col1_runs
        .iter()
        .rev()
        .filter_map(|r| r.get("text").and_then(Value::as_str))
        .map(parse_clock)
        .find(|d| *d > 0.0)
        .or_else(|| {
            it.pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text")
                .map(|t| parse_clock(&text(t)))
        })
        .unwrap_or(0.0);
    let cover = pick_thumb(it.get("thumbnail").unwrap_or(&Value::Null));
    Some(finish_track(
        id,
        title,
        artists,
        flex_name,
        album,
        duration,
        cover,
        item_kind(it, kind_hint),
        fb,
    ))
}

pub fn two_row_track(it: &Value, fb: &Fallback) -> Option<Track> {
    let watch = it.pointer("/navigationEndpoint/watchEndpoint")?;
    let id = watch
        .get("videoId")
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?
        .to_owned();
    let subtitle = it.get("subtitle").unwrap_or(&Value::Null);
    let (artists, album) = artists_and_album(runs(subtitle));
    let flex_name = if artists.is_empty() {
        flex_artist_name(&text(subtitle))
    } else {
        None
    };
    let title = it.get("title").map(text).unwrap_or_default();
    let cover = pick_thumb(it.get("thumbnailRenderer").unwrap_or(&Value::Null));
    Some(finish_track(
        id,
        title,
        artists,
        flex_name,
        album,
        0.0,
        cover,
        watch_kind(Some(watch), None),
        fb,
    ))
}

pub fn panel_track(pr: &Value) -> Option<Track> {
    let id = pr
        .get("videoId")
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?
        .to_owned();
    let byline = pr.get("longBylineText").unwrap_or(&Value::Null);
    let (artists, album) = artists_and_album(runs(byline));
    let flex_name = if artists.is_empty() {
        flex_artist_name(&text(byline))
    } else {
        None
    };
    let title = pr.get("title").map(text).unwrap_or_default();
    let duration = pr
        .get("lengthText")
        .map(|t| parse_clock(&text(t)))
        .unwrap_or(0.0);
    let cover = pick_thumb(pr.get("thumbnail").unwrap_or(&Value::Null));
    let kind = watch_kind(pr.pointer("/navigationEndpoint/watchEndpoint"), None);
    Some(finish_track(
        id,
        title,
        artists,
        flex_name,
        album,
        duration,
        cover,
        kind,
        &Fallback::default(),
    ))
}

pub fn playlist_card(it: &Value) -> Option<PlaylistCard> {
    let (browse_id, page) = browse_target(it).or_else(|| {
        it.pointer("/title")
            .and_then(|t| runs(t).first())
            .and_then(browse_target)
    })?;
    let kind = match page {
        "ALBUM" => "album",
        "PLAYLIST" => "playlist",
        _ => return None,
    };
    let title = flex_column(it, 0)
        .map(text)
        .or_else(|| it.get("title").map(text))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Playlist".into());
    let subtitle = flex_column(it, 1)
        .map(text)
        .or_else(|| it.get("subtitle").map(text))
        .unwrap_or_default();
    let thumb = it
        .get("thumbnail")
        .or_else(|| it.get("thumbnailRenderer"))
        .map(pick_thumb)
        .unwrap_or_default();
    Some(PlaylistCard {
        id: strip_vl(browse_id).to_owned(),
        kind: kind.into(),
        browse_id: browse_id.to_owned(),
        title,
        subtitle,
        cover: thumb,
    })
}

pub fn artist_card(it: &Value) -> Option<ArtistCard> {
    let name = flex_column(it, 0)
        .map(text)
        .or_else(|| it.get("title").map(text))
        .filter(|n| !n.is_empty())?;
    let id = browse_target(it)
        .map(|(id, _)| id)
        .filter(|id| is_channel_id(id))
        .unwrap_or("")
        .to_owned();
    Some(ArtistCard {
        name,
        id,
        cover: pick_thumb(it.get("thumbnail").unwrap_or(&Value::Null)),
    })
}

pub fn dedupe_tracks(list: Vec<Track>) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter()
        .filter(|t| seen.insert(t.id.clone()))
        .collect()
}

pub fn dedupe_cards(list: Vec<PlaylistCard>) -> Vec<PlaylistCard> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter()
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clock_like_the_app() {
        assert_eq!(parse_clock("3:45"), 225.0);
        assert_eq!(parse_clock("1:02:03"), 3723.0);
        assert_eq!(parse_clock(" 4:09 "), 249.0);
        assert_eq!(parse_clock("4"), 0.0);
        assert_eq!(parse_clock("a:bc"), 0.0);
        assert_eq!(parse_clock("1:2:3:4"), 0.0);
        assert_eq!(parse_clock("1:234"), 0.0);
    }

    #[test]
    fn thumb_resize_rule() {
        assert_eq!(
            resize_thumb("https://lh3.x/abc=w120-h120-l90-rj"),
            "https://lh3.x/abc=w544-h544-l90-rj"
        );
        assert_eq!(
            resize_thumb("https://lh3.x/abc=w60-h60-p-l90-rj"),
            "https://lh3.x/abc=w544-h544-l90-rj"
        );
        assert_eq!(
            resize_thumb("https://lh3.x/abc=s1200"),
            "https://lh3.x/abc=s1200"
        );
        assert_eq!(
            resize_thumb("https://i.ytimg.com/vi/x/hqdefault.jpg"),
            "https://i.ytimg.com/vi/x/hqdefault.jpg"
        );
        assert_eq!(
            pick_thumb(&json!({"thumbnails":[{"url":"//a=w1-h1"}]})),
            "https://a=w544-h544-l90-rj"
        );
    }

    #[test]
    fn color_is_stable_hsl() {
        let (a, b) = color_from_id("dQw4w9WgXcQ");
        assert!(a.starts_with("hsl(") && a.ends_with(", 85%, 55%)"));
        assert!(b.ends_with(", 75%, 45%)"));
        assert_eq!(color_from_id("dQw4w9WgXcQ"), (a, b));
    }

    #[test]
    fn ids() {
        assert!(is_channel_id("UCaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!is_channel_id("UCaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!is_channel_id("MPREb_aaaaaaaaaaaaaaaaaaa"));
        assert!(is_video_id("mrTQ0Buu2Us"));
        assert!(!is_video_id("mrTQ0Buu2U"));
        assert_eq!(strip_vl("VLPLabc"), "PLabc");
    }
}
