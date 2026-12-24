use serde_json::{json, Value};

use super::playlist_utils::{interpret_edit_response, EditResult};
use super::{Client, InnertubeError};

pub async fn set_like(client: &Client, video_id: &str, like: bool) -> Result<(), InnertubeError> {
    let endpoint = if like { "like/like" } else { "like/removelike" };
    client
        .post(endpoint, json!({ "target": { "videoId": video_id } }))
        .await
        .map(|_| ())
}

pub async fn edit_playlist(
    client: &Client,
    playlist_id: &str,
    actions: Vec<Value>,
) -> Result<(EditResult, Value), InnertubeError> {
    let res = client
        .post(
            "browse/edit_playlist",
            json!({ "playlistId": playlist_id, "actions": actions }),
        )
        .await?;
    Ok((interpret_edit_response(Some(&res)), res))
}

pub(crate) fn delete_succeeded(data: &Value, playlist_id: &str) -> bool {
    match interpret_edit_response(Some(data)) {
        EditResult::Ok => true,
        EditResult::Failed => false,
        EditResult::Unknown => data
            .pointer("/command/commandExecutorCommand/commands")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| {
                c.pointer("/handlePlaylistDeletionCommand/playlistId")?
                    .as_str()
            })
            .any(|id| id == playlist_id),
    }
}

pub async fn delete_playlist(client: &Client, playlist_id: &str) -> Result<(), InnertubeError> {
    let res = client
        .post("playlist/delete", json!({ "playlistId": playlist_id }))
        .await?;
    if delete_succeeded(&res, playlist_id) {
        Ok(())
    } else {
        Err(InnertubeError::Other(
            "O YouTube não confirmou a exclusão da playlist.".into(),
        ))
    }
}

pub async fn create_playlist(
    client: &Client,
    title: &str,
    video_ids: &[String],
) -> Result<String, InnertubeError> {
    let res = client
        .post(
            "playlist/create",
            json!({ "title": title, "privacyStatus": "PRIVATE", "videoIds": video_ids }),
        )
        .await?;
    res.get("playlistId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(InnertubeError::Parse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_requires_explicit_success() {
        let ok = |data: Value| delete_succeeded(&data, "PL1");
        let confirmed = |id: &str| {
            json!({ "command": { "commandExecutorCommand": { "commands": [
            { "handlePlaylistDeletionCommand": { "playlistId": id } },
            { "removeFromGuideSectionAction": {} }
        ] } } })
        };
        assert!(ok(json!({ "status": "STATUS_SUCCEEDED" })));
        assert!(ok(confirmed("PL1")));
        assert!(!ok(confirmed("PL2")));
        assert!(!ok(json!({ "status": "STATUS_FAILED" })));
        assert!(!ok(json!({})));
        assert!(!ok(Value::Null));
    }
}
