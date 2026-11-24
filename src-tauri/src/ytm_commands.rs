use serde::Serialize;
use tauri::{State, WebviewWindow};
use yimusic_core::innertube::parse::{is_channel_id, is_video_id};
use yimusic_core::innertube::playlist_utils::is_set_video_id;
use yimusic_core::service::clean_text;
use yimusic_types::{
    AppError, ArtistData, HomeData, LibraryData, LyricsData, PlaylistData, RelatedData,
};

use crate::state::AppState;
use crate::MAIN_WINDOW;

type CmdResult<T> = Result<T, AppError>;

fn guard(window: &WebviewWindow, state: &AppState, command: &'static str) -> CmdResult<()> {
    if window.label() != MAIN_WINDOW {
        return Err(AppError::new("forbidden", "Janela não autorizada."));
    }
    crate::auth::ensure_unlocked(state)?;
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

async fn refresh_playlist_snapshot(state: &AppState, playlist_id: &str) {
    match state.ytm.playlist(playlist_id).await {
        Ok(data) if data.complete => {
            state
                .sync
                .record_playlist_snapshot_mutated(&data, "playlist");
        }
        Ok(_) => {
            tracing::warn!(
                "sync: playlist {playlist_id} incompleta após mutação; refresh pendente"
            );
            state.sync.record_playlist_mutation(playlist_id);
        }
        Err(e) => {
            tracing::warn!("sync: releitura de {playlist_id} falhou: {e}; refresh pendente");
            state.sync.record_playlist_mutation(playlist_id);
        }
    }
}

fn video_id(id: &str) -> CmdResult<&str> {
    is_video_id(id).then_some(id).ok_or_else(AppError::invalid)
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
    let data = state.ytm.playlist(browse_id(&id)?).await?;
    state.sync.record_playlist_snapshot(&data, "playlist");
    Ok(data)
}

#[tauri::command]
pub async fn ytm_album(
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<PlaylistData> {
    guard(&window, &state, "ytm_album")?;
    let data = state.ytm.album(browse_id(&id)?).await?;
    state.sync.record_playlist_snapshot(&data, "album");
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
    force: Option<bool>,
) -> CmdResult<()> {
    guard(&window, &state, "ytm_playlist_add")?;
    let vid = self::video_id(&video_id)?;
    let pid = browse_id(&playlist_id)?;
    state
        .ytm
        .playlist_add(pid, vid, force == Some(true))
        .await?;
    refresh_playlist_snapshot(&state, pid).await;
    Ok(())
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
    refresh_playlist_snapshot(&state, pid).await;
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
    refresh_playlist_snapshot(&state, pid).await;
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
    refresh_playlist_snapshot(&state, pid).await;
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
    refresh_playlist_snapshot(&state, pid).await;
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
    refresh_playlist_snapshot(&state, &id).await;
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
    let external = state.lock().lyrics_external();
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
) -> CmdResult<CoverColorResult> {
    guard(&window, &state, "ytm_cover_color")?;
    let (color, secondary_color) = state.ytm.cover_colors(&url).await?;
    Ok(CoverColorResult {
        color,
        secondary_color,
    })
}
