use serde_json::{json, Value};
use yimusic_types::{RelatedData, Track};

use super::parse::{dedupe_tracks, is_video_id, panel_track, str_at, text};
use super::playlist_utils::version_ids;
use super::{Client, InnertubeError};

fn tabs(res: &Value) -> &[Value] {
    res.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn panel(res: &Value) -> Option<&Value> {
    tabs(res)
        .first()?
        .pointer("/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer")
}

fn panel_groups(p: &Value) -> Vec<(Value, Vec<Value>)> {
    p.get("contents")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| {
            if let Some(v) = c.get("playlistPanelVideoRenderer") {
                return Some((v.clone(), Vec::new()));
            }
            let w = c.get("playlistPanelVideoWrapperRenderer")?;
            let primary = w
                .pointer("/primaryRenderer/playlistPanelVideoRenderer")?
                .clone();
            let counterparts = w
                .get("counterpart")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|x| {
                            x.pointer("/counterpartRenderer/playlistPanelVideoRenderer")
                                .cloned()
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some((primary, counterparts))
        })
        .collect()
}

pub fn panel_tracks(p: &Value) -> Vec<Track> {
    panel_groups(p)
        .iter()
        .filter_map(|(primary, _)| panel_track(primary))
        .collect()
}

async fn up_next(client: &Client, video_id: &str) -> Result<Value, InnertubeError> {
    let res = client
        .post("next", json!({ "videoId": video_id, "isAudioOnly": true }))
        .await?;
    let p = panel(&res).ok_or(InnertubeError::Parse)?;
    if p.get("playlistId").is_some() {
        return Ok(res);
    }
    let automix = p
        .get("contents")
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find_map(|c| c.pointer("/automixPreviewVideoRenderer/content/automixPlaylistVideoRenderer/navigationEndpoint/watchPlaylistEndpoint")));
    match automix {
        Some(ep) => {
            let mut body = json!({ "videoId": video_id, "isAudioOnly": true, "playlistId": ep.get("playlistId").cloned().unwrap_or(Value::Null) });
            if let Some(params) = ep.get("params") {
                body["params"] = params.clone();
            }
            client.post("next", body).await
        }
        None => Ok(res),
    }
}

pub async fn related(client: &Client, video_id: &str) -> Result<RelatedData, InnertubeError> {
    if !is_video_id(video_id) {
        return Ok(RelatedData::default());
    }
    let res = up_next(client, video_id).await?;
    let tracks: Vec<Track> = panel(&res)
        .map(panel_groups)
        .unwrap_or_default()
        .iter()
        .filter_map(|(primary, _)| panel_track(primary))
        .filter(|t| t.id != video_id)
        .collect();
    Ok(RelatedData {
        tracks: dedupe_tracks(tracks),
    })
}

pub async fn track_from_link(client: &Client, video_id: &str) -> Option<Track> {
    let res = match client
        .post("next", json!({ "videoId": video_id, "isAudioOnly": true }))
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("link na busca não abriu: {e}");
            return None;
        }
    };
    panel(&res)
        .map(panel_groups)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|(p, c)| std::iter::once(p).chain(c))
        .find(|v| v.get("videoId").and_then(Value::as_str) == Some(video_id))
        .and_then(|v| panel_track(&v))
}

pub async fn version_ids_of(client: &Client, video_id: &str) -> Vec<String> {
    let Ok(res) = up_next(client, video_id).await else {
        return Vec::new();
    };
    let Some((primary, counterparts)) = panel(&res)
        .map(panel_groups)
        .and_then(|g| g.into_iter().next())
    else {
        return Vec::new();
    };
    let group: Vec<String> = std::iter::once(&primary)
        .chain(&counterparts)
        .filter_map(|v| v.get("videoId").and_then(Value::as_str).map(str::to_owned))
        .collect();
    version_ids(&group, video_id)
}

pub async fn youtube_lyrics(
    client: &Client,
    video_id: &str,
) -> Result<Option<String>, InnertubeError> {
    if !is_video_id(video_id) {
        return Ok(None);
    }
    let res = client
        .post("next", json!({ "videoId": video_id, "isAudioOnly": true }))
        .await?;
    let browse_id = tabs(&res).iter().find_map(|t| {
        let ep = t.pointer("/tabRenderer/endpoint/browseEndpoint")?;
        let page = str_at(
            ep,
            "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        )?;
        (page == "MUSIC_PAGE_TYPE_TRACK_LYRICS").then(|| ep.get("browseId")?.as_str())?
    });
    let Some(browse_id) = browse_id else {
        return Ok(None);
    };
    let page = client
        .post("browse", json!({ "browseId": browse_id }))
        .await?;
    let lyrics = page
        .pointer("/contents/sectionListRenderer/contents")
        .and_then(Value::as_array)
        .and_then(|l| {
            l.iter()
                .find_map(|s| s.pointer("/musicDescriptionShelfRenderer/description"))
        })
        .map(text)
        .filter(|t| !t.trim().is_empty());
    Ok(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str) -> Value {
        json!({ "videoId": id, "title": { "runs": [{ "text": id }] }, "longBylineText": { "runs": [{ "text": "Artista" }] }, "lengthText": { "runs": [{ "text": "3:00" }] } })
    }

    #[test]
    fn groups_unwrap_wrapper_and_counterpart() {
        let p = json!({ "contents": [
            { "playlistPanelVideoRenderer": video("aaaaaaaaaaa") },
            { "playlistPanelVideoWrapperRenderer": {
                "primaryRenderer": { "playlistPanelVideoRenderer": video("bbbbbbbbbbb") },
                "counterpart": [{ "counterpartRenderer": { "playlistPanelVideoRenderer": video("ccccccccccc") } }] } },
            { "automixPreviewVideoRenderer": {} }
        ]});
        let g = panel_groups(&p);
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].0["videoId"], "bbbbbbbbbbb");
        assert_eq!(g[1].1[0]["videoId"], "ccccccccccc");
        let t = panel_track(&g[0].0).unwrap();
        assert_eq!((t.duration, t.artist.as_str()), (180.0, "Artista"));
    }
}
