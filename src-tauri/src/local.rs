use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use yimusic_core::local::{Report, SharedLibrary};
use yimusic_types::{events, is_local_id, AppError, LyricsData, Track};

use crate::state::AppState;
use crate::{main_only, MAIN_WINDOW};

type CmdResult<T> = Result<T, AppError>;

#[derive(Clone, Serialize)]
struct Progress {
    done: usize,
    total: usize,
}

fn local_err(message: impl Into<String>) -> AppError {
    AppError::new("local", message)
}

fn guard(window: &WebviewWindow, state: &AppState, command: &'static str) -> CmdResult<()> {
    main_only(window)?;
    if state.rate.allow(command) {
        Ok(())
    } else {
        Err(AppError::new(
            "rate_limited",
            "Muitas solicitações seguidas. Aguarde um instante.",
        ))
    }
}

fn test_pick() -> Option<Vec<PathBuf>> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var_os("YIMUSIC_TEST_PICK").map(|v| std::env::split_paths(&v).collect())
}

async fn pick(window: &WebviewWindow, folder: bool) -> Vec<PathBuf> {
    if let Some(paths) = test_pick() {
        return paths;
    }
    let dialog = rfd::AsyncFileDialog::new().set_parent(window);
    if folder {
        let picked = dialog
            .set_title("Escolha a pasta das suas músicas")
            .pick_folder()
            .await;
        picked.map(|f| f.path().to_owned()).into_iter().collect()
    } else {
        let picked = dialog
            .set_title("Escolha suas músicas")
            .add_filter("Músicas", &yimusic_audio::decode::EXTENSIONS)
            .pick_files()
            .await;
        picked
            .unwrap_or_default()
            .iter()
            .map(|f| f.path().to_owned())
            .collect()
    }
}

async fn work(
    app: AppHandle,
    job: impl FnOnce(&SharedLibrary, &(dyn Fn(usize, usize) + Sync)) -> Result<Report, String>
        + Send
        + 'static,
) -> CmdResult<Report> {
    let library = app.state::<SharedLibrary>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let progress = |done: usize, total: usize| {
            if done == total || done.is_multiple_of(5) {
                let _ = app.emit_to(
                    MAIN_WINDOW,
                    events::LOCAL_PROGRESS,
                    Progress { done, total },
                );
            }
        };
        let report = job(&library, &progress);
        let _ = app.emit_to(MAIN_WINDOW, events::LOCAL_CHANGED, ());
        report
    })
    .await
    .map_err(|e| local_err(e.to_string()))?
    .map_err(local_err)
}

#[tauri::command]
pub fn local_list(
    window: WebviewWindow,
    library: State<'_, SharedLibrary>,
) -> CmdResult<Vec<Track>> {
    main_only(&window)?;
    Ok(library.tracks())
}

#[tauri::command]
pub async fn local_add(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    folder: bool,
) -> CmdResult<Report> {
    guard(&window, &state, "local_add")?;
    let paths = pick(&window, folder).await;
    if paths.is_empty() {
        return Ok(Report::default());
    }
    work(app, move |library, progress| library.add(&paths, progress)).await
}

#[tauri::command]
pub async fn local_refresh(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<Report> {
    guard(&window, &state, "local_refresh")?;
    work(app, |library, progress| library.refresh(progress)).await
}

#[tauri::command]
pub fn local_remove(
    app: AppHandle,
    window: WebviewWindow,
    library: State<'_, SharedLibrary>,
    ids: Vec<String>,
) -> CmdResult<usize> {
    main_only(&window)?;
    let removed = library.remove(&ids).map_err(local_err)?;
    let _ = app.emit_to(MAIN_WINDOW, events::LOCAL_CHANGED, ());
    Ok(removed)
}

#[tauri::command]
pub async fn local_lyrics(
    window: WebviewWindow,
    library: State<'_, SharedLibrary>,
    id: String,
) -> CmdResult<Option<LyricsData>> {
    main_only(&window)?;
    if !is_local_id(&id) {
        return Err(AppError::invalid());
    }
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library.lyrics(&id))
        .await
        .map_err(|e| local_err(e.to_string()))
}
