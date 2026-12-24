use serde::Serialize;
use std::collections::HashSet;
use std::time::Duration;
use tauri::{State, WebviewWindow};
use yimusic_core::innertube::parse::{is_channel_id, is_video_id};
use yimusic_core::innertube::playlist_utils::is_set_video_id;
use yimusic_core::service::clean_text;
use yimusic_types::{
    AddOutcome, AppError, ArtistData, HomeData, LibraryData, LyricsData, PlaylistData, RelatedData,
    Track,
};

use crate::state::AppState;

type CmdResult<T> = Result<T, AppError>;

fn guard(window: &WebviewWindow, state: &AppState, command: &'static str) -> CmdResult<()> {
    crate::main_only(window)?;
    yimusic_types::containment::youtube()?;
    if !state.rate.allow(command) {
        return Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ));
    }
    Ok(())
}

fn browse_id(id: &str) -> CmdResult<&str> {
    let ok = (2..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then_some(id).ok_or_else(AppError::invalid)
}

async fn refresh_playlist_snapshot(
    state: &AppState,
    playlist_id: &str,
    expected: &PlaylistExpectation,
) {
    const RETRY_DELAYS_MS: [u64; 3] = [0, 200, 500];
    for (attempt, delay) in RETRY_DELAYS_MS.iter().enumerate() {
        if *delay > 0 {
            tokio::time::sleep(Duration::from_millis(*delay)).await;
        }
        state.ytm.invalidate_playlist_page(playlist_id);
        let epoch = state.sync.playlist_epoch(playlist_id);
        let result = state.ytm.playlist(playlist_id).await;
        if let RefreshDecision::Mutated(data) = decide_refresh(result, expected) {
            if state
                .sync
                .record_playlist_snapshot_mutated_at(&data, "playlist", epoch)
            {
                return;
            }
        }
        if attempt + 1 == RETRY_DELAYS_MS.len() {
            break;
        }
    }
    tracing::warn!(
        "sync: mutação de {playlist_id} não confirmada; refresh pendente sem sobrescrever snapshot"
    );
    state.sync.record_playlist_refresh_pending(playlist_id);
}

enum PlaylistExpectation {
    ContainsCopy {
        video_id: String,
        set_video_id: String,
    },
    AllVideos(Vec<String>),
    Removed {
        video_id: String,
        set_video_id: Option<String>,
    },
    Replaced {
        old_set_video_id: Option<String>,
        new_video_id: String,
    },
    Deduped,
    Updated {
        title: Option<String>,
        description: Option<String>,
    },
}

enum RefreshDecision {
    Mutated(PlaylistData),
    Pending,
}

fn decide_refresh(
    result: Result<PlaylistData, AppError>,
    expected: &PlaylistExpectation,
) -> RefreshDecision {
    match result {
        Ok(data) if data.complete && playlist_matches(&data, expected) => {
            RefreshDecision::Mutated(data)
        }
        _ => RefreshDecision::Pending,
    }
}

fn playlist_matches(data: &PlaylistData, expected: &PlaylistExpectation) -> bool {
    match expected {
        PlaylistExpectation::ContainsCopy {
            video_id,
            set_video_id,
        } => data
            .tracks
            .iter()
            .any(|t| &t.id == video_id && t.set_video_ids.iter().any(|set| set == set_video_id)),
        PlaylistExpectation::AllVideos(video_ids) => video_ids
            .iter()
            .all(|id| data.tracks.iter().any(|t| &t.id == id)),
        PlaylistExpectation::Removed {
            video_id,
            set_video_id,
        } => match set_video_id {
            Some(set) => !data
                .tracks
                .iter()
                .any(|t| t.set_video_ids.iter().any(|s| s == set)),
            None => !data.tracks.iter().any(|t| &t.id == video_id),
        },
        PlaylistExpectation::Replaced {
            old_set_video_id,
            new_video_id,
        } => {
            let new_present = data.tracks.iter().any(|t| &t.id == new_video_id);
            let old_absent = old_set_video_id.as_ref().is_none_or(|set| {
                !data
                    .tracks
                    .iter()
                    .any(|t| t.set_video_ids.iter().any(|s| s == set))
            });
            new_present && old_absent
        }
        PlaylistExpectation::Deduped => {
            let mut seen = HashSet::new();
            data.tracks
                .iter()
                .filter(|t| !t.id.is_empty())
                .all(|t| seen.insert(t.id.as_str()))
        }
        PlaylistExpectation::Updated { title, description } => {
            title.as_ref().is_none_or(|title| data.name == *title)
                && description
                    .as_ref()
                    .is_none_or(|description| data.description == *description)
        }
    }
}

fn video_id(id: &str) -> CmdResult<&str> {
    is_video_id(id).then_some(id).ok_or_else(AppError::invalid)
}

#[tauri::command]
pub async fn ytm_search(
    window: WebviewWindow,
    state: State<'_, AppState>,
    query: String,
) -> CmdResult<yimusic_types::SearchResult> {
    guard(&window, &state, "ytm_search")?;
    if clean_text(&query, 200).is_empty() {
        return Err(AppError::invalid());
    }
    state.ytm.search(&query).await.map_err(Into::into)
}

#[tauri::command]
pub async fn ytm_home(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<HomeData> {
    guard(&window, &state, "ytm_home")?;
    state.ytm.home().await
}

#[tauri::command]
pub async fn ytm_library(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<LibraryData> {
    guard(&window, &state, "ytm_library")?;
    let data = state.ytm.library().await?;
    state.sync.record_library_snapshot(&data.playlists);
    Ok(data)
}

#[tauri::command]
pub async fn ytm_liked(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<PlaylistData> {
    guard(&window, &state, "ytm_liked")?;
    let data = state.ytm.liked().await?;
    state.sync.record_liked_snapshot(&data.tracks);
    Ok(data)
}

#[tauri::command]
pub async fn ytm_playlist(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<PlaylistData> {
    guard(&window, &state, "ytm_playlist")?;
    let pid = browse_id(&id)?;
    let epoch = state.sync.playlist_epoch(pid);
    let data = state.ytm.playlist(pid).await?;
    state
        .sync
        .record_playlist_snapshot_at(&data, "playlist", epoch);
    Ok(state.ytm.with_pending_added(data))
}

#[tauri::command]
pub async fn ytm_album(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<PlaylistData> {
    guard(&window, &state, "ytm_album")?;
    let pid = browse_id(&id)?;
    let epoch = state.sync.playlist_epoch(pid);
    let data = state.ytm.album(pid).await?;
    state
        .sync
        .record_playlist_snapshot_at(&data, "album", epoch);
    Ok(data)
}

#[tauri::command]
pub async fn ytm_artist(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<ArtistData> {
    guard(&window, &state, "ytm_artist")?;
    if !is_channel_id(&id) {
        return Err(AppError::invalid());
    }
    state.ytm.artist(&id).await
}

#[tauri::command]
pub async fn ytm_related(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<RelatedData> {
    guard(&window, &state, "ytm_related")?;
    state.ytm.related(video_id(&id)?).await
}

#[tauri::command]
pub async fn ytm_like(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    like: bool,
) -> CmdResult<()> {
    guard(&window, &state, "ytm_like")?;
    let vid = video_id(&id)?;
    state.ytm.like(vid, like).await?;
    state.sync.record_like_toggle(vid, like);
    Ok(())
}

#[tauri::command]
pub async fn ytm_playlist_add(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
    video_id: String,
    track: Option<Track>,
    force: Option<bool>,
) -> CmdResult<AddOutcome> {
    guard(&window, &state, "ytm_playlist_add")?;
    let vid = self::video_id(&video_id)?;
    let pid = browse_id(&playlist_id)?;
    let track = track.filter(|t| t.id.as_str() == vid);
    let outcome = state
        .ytm
        .playlist_add(pid, vid, track.as_ref(), force == Some(true))
        .await?;
    refresh_playlist_snapshot(
        &state,
        pid,
        &PlaylistExpectation::ContainsCopy {
            video_id: outcome.listed_video_id.clone(),
            set_video_id: outcome.set_video_id.clone(),
        },
    )
    .await;
    Ok(outcome)
}

#[tauri::command]
pub async fn ytm_playlist_remove(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
    video_id: String,
    set_video_id: Option<String>,
) -> CmdResult<String> {
    guard(&window, &state, "ytm_playlist_remove")?;
    if set_video_id.as_deref().is_some_and(|s| !is_set_video_id(s)) {
        return Err(AppError::invalid());
    }
    let vid = self::video_id(&video_id)?;
    let pid = browse_id(&playlist_id)?;
    let set = state
        .ytm
        .playlist_remove(pid, vid, set_video_id.as_deref())
        .await?;
    refresh_playlist_snapshot(
        &state,
        pid,
        &PlaylistExpectation::Removed {
            video_id: vid.to_owned(),
            set_video_id: set_video_id.clone(),
        },
    )
    .await;
    Ok(set)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceResult {
    old_set_video_id: String,
    new_set_video_id: String,
}

#[tauri::command]
pub async fn ytm_playlist_replace(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
    old_video_id: String,
    old_set_video_id: Option<String>,
    new_video_id: String,
    force: Option<bool>,
) -> CmdResult<ReplaceResult> {
    guard(&window, &state, "ytm_playlist_replace")?;
    if old_set_video_id
        .as_deref()
        .is_some_and(|s| !is_set_video_id(s))
    {
        return Err(AppError::invalid());
    }
    let pid = browse_id(&playlist_id)?;
    let (old_set, new_set) = state
        .ytm
        .playlist_replace(
            pid,
            video_id(&old_video_id)?,
            old_set_video_id.as_deref(),
            video_id(&new_video_id)?,
            force == Some(true),
        )
        .await?;
    refresh_playlist_snapshot(
        &state,
        pid,
        &PlaylistExpectation::Replaced {
            old_set_video_id: Some(old_set.clone()),
            new_video_id: new_video_id.clone(),
        },
    )
    .await;
    Ok(ReplaceResult {
        old_set_video_id: old_set,
        new_set_video_id: new_set,
    })
}

#[tauri::command]
pub async fn ytm_playlist_dedupe(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
) -> CmdResult<usize> {
    guard(&window, &state, "ytm_playlist_dedupe")?;
    let pid = browse_id(&playlist_id)?;
    let removed = state.ytm.playlist_dedupe(pid).await?;
    refresh_playlist_snapshot(&state, pid, &PlaylistExpectation::Deduped).await;
    Ok(removed)
}

#[tauri::command]
pub async fn ytm_playlist_update(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
    title: Option<String>,
    description: Option<String>,
) -> CmdResult<()> {
    guard(&window, &state, "ytm_playlist_update")?;
    if title.is_none() && description.is_none() {
        return Err(AppError::invalid());
    }
    let description = description.map(|d| clean_text(&d, 1000));
    let pid = browse_id(&playlist_id)?;
    state
        .ytm
        .playlist_update(pid, title.as_deref(), description.as_deref())
        .await?;
    refresh_playlist_snapshot(
        &state,
        pid,
        &PlaylistExpectation::Updated {
            title: title.as_deref().map(|t| clean_text(t, 150)),
            description: description.clone(),
        },
    )
    .await;
    Ok(())
}

#[tauri::command]
pub async fn ytm_playlist_delete(
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist_id: String,
) -> CmdResult<()> {
    guard(&window, &state, "ytm_playlist_delete")?;
    let pid = browse_id(&playlist_id)?;
    state.ytm.playlist_delete(pid).await?;
    state.sync.record_playlist_deleted(pid);
    Ok(())
}

#[tauri::command]
pub async fn ytm_playlist_create(
    window: WebviewWindow,
    state: State<'_, AppState>,
    title: String,
    video_ids: Vec<String>,
) -> CmdResult<String> {
    guard(&window, &state, "ytm_playlist_create")?;
    if video_ids.is_empty() || video_ids.len() > 200 {
        return Err(AppError::invalid());
    }
    let id = state.ytm.playlist_create(&title, &video_ids).await?;
    // A playlist nova ainda não tem snapshot em `pending`; relê para gravar
    // com timestamp de mutação. Falha/leitura incompleta fica pendente para a
    // próxima leitura completa.
    refresh_playlist_snapshot(
        &state,
        &id,
        &PlaylistExpectation::AllVideos(video_ids.clone()),
    )
    .await;
    Ok(id)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ytm_lyrics(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<f64>,
) -> CmdResult<LyricsData> {
    guard(&window, &state, "ytm_lyrics")?;
    let id = if is_video_id(&id) { id } else { String::new() };
    let duration = duration
        .filter(|d| d.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 24.0 * 3600.0);
    let external = state.prefs().lyrics_external();
    Ok(state
        .ytm
        .lyrics(
            &id,
            &clean_text(&title, 200),
            &clean_text(&artist, 200),
            &clean_text(album.as_deref().unwrap_or(""), 200),
            duration,
            external,
        )
        .await)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverColorResult {
    color: String,
    secondary_color: String,
}

#[tauri::command]
pub async fn ytm_cover_color(
    window: WebviewWindow,
    state: State<'_, AppState>,
    url: String,
    color: Option<String>,
    secondary_color: Option<String>,
) -> CmdResult<CoverColorResult> {
    guard(&window, &state, "ytm_cover_color")?;
    let (color, secondary_color) = state
        .ytm
        .cover_colors_or(&url, color.as_deref(), secondary_color.as_deref())
        .await?;
    Ok(CoverColorResult {
        color,
        secondary_color,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use yimusic_types::Track;

    fn playlist(complete: bool, ids: &[&str]) -> PlaylistData {
        PlaylistData {
            id: "PL123".into(),
            name: "Teste".into(),
            tracks: ids
                .iter()
                .map(|id| Track {
                    id: (*id).into(),
                    ..Track::default()
                })
                .collect(),
            complete,
            ..PlaylistData::default()
        }
    }

    #[test]
    fn refresh_decision_accepts_confirmed_complete_read() {
        let decision = decide_refresh(
            Ok(playlist(true, &["dQw4w9WgXcQ"])),
            &PlaylistExpectation::AllVideos(vec!["dQw4w9WgXcQ".into()]),
        );
        assert!(matches!(decision, RefreshDecision::Mutated(_)));
    }

    #[test]
    fn refresh_decision_rejects_incomplete_and_failed_reads() {
        let expected = PlaylistExpectation::AllVideos(vec!["dQw4w9WgXcQ".into()]);
        assert!(matches!(
            decide_refresh(Ok(playlist(false, &["dQw4w9WgXcQ"])), &expected),
            RefreshDecision::Pending
        ));
        assert!(matches!(
            decide_refresh(Err(AppError::new("error", "falha")), &expected),
            RefreshDecision::Pending
        ));
    }

    #[test]
    fn refresh_decision_rejects_stale_read_without_expected_delta() {
        let decision = decide_refresh(
            Ok(playlist(true, &["9bZkp7q19f0"])),
            &PlaylistExpectation::AllVideos(vec!["dQw4w9WgXcQ".into()]),
        );
        assert!(matches!(decision, RefreshDecision::Pending));
    }

    #[test]
    fn add_refresh_requires_expected_set_and_complete_read() {
        let mut data = playlist(true, &["dQw4w9WgXcQ"]);
        data.tracks[0].set_video_ids = vec!["OLD".into()];
        let expected = PlaylistExpectation::ContainsCopy {
            video_id: "dQw4w9WgXcQ".into(),
            set_video_id: "NEW".into(),
        };
        assert!(!playlist_matches(&data, &expected));
        assert!(matches!(
            decide_refresh(Ok(data.clone()), &expected),
            RefreshDecision::Pending
        ));

        data.tracks[0].set_video_ids.push("NEW".into());
        assert!(matches!(
            decide_refresh(Ok(data.clone()), &expected),
            RefreshDecision::Mutated(_)
        ));
        data.complete = false;
        assert!(matches!(
            decide_refresh(Ok(data), &expected),
            RefreshDecision::Pending
        ));
    }

    #[test]
    fn remove_and_dedupe_expectations_check_content() {
        let mut playlist = playlist(true, &["dQw4w9WgXcQ"]);
        playlist.tracks[0].set_video_ids = vec!["SET1".into()];
        assert!(!playlist_matches(
            &playlist,
            &PlaylistExpectation::Removed {
                video_id: "dQw4w9WgXcQ".into(),
                set_video_id: Some("SET1".into()),
            }
        ));
        assert!(playlist_matches(
            &playlist,
            &PlaylistExpectation::Removed {
                video_id: "9bZkp7q19f0".into(),
                set_video_id: None,
            }
        ));
        assert!(playlist_matches(&playlist, &PlaylistExpectation::Deduped));
        let copy = playlist.tracks[0].clone();
        playlist.tracks.push(copy);
        assert!(!playlist_matches(&playlist, &PlaylistExpectation::Deduped));
    }
}
