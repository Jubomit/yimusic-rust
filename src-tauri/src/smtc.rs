use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use windows::core::{factory, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Button, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

use crate::MAIN_WINDOW;

pub const SEEK: &str = "player:media-seek";
const TICKS: f64 = 10_000_000.0;

#[derive(Clone, Default, PartialEq)]
pub struct Shown {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
}

#[derive(Default)]
pub struct Controls {
    inner: Mutex<Option<SystemMediaTransportControls>>,
    shown: Mutex<Shown>,
}

fn span(secs: f64) -> TimeSpan {
    TimeSpan {
        Duration: (secs.clamp(0.0, 1e8) * TICKS) as i64,
    }
}

impl Controls {
    pub fn install(app: &AppHandle) {
        if let Err(e) = Self::connect(app) {
            tracing::warn!("controles de mídia do Windows indisponíveis: {e}");
        }
    }

    fn connect(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
        let window = app.get_webview_window(MAIN_WINDOW).ok_or("sem janela")?;
        let hwnd = window.hwnd()?;
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: `hwnd` é da janela principal, viva durante a chamada.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsEnabled(false)?;
        let handle = app.clone();
        controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            windows::Media::SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let action = match args.Button()? {
                    Button::Play => "play",
                    Button::Pause => "pause",
                    Button::Next => "next",
                    Button::Previous => "previous",
                    _ => return Ok(()),
                };
                crate::desktop::send_action(&handle, action);
            }
            Ok(())
        }))?;
        let handle = app.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            windows::Media::PlaybackPositionChangeRequestedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let at = args.RequestedPlaybackPosition()?.Duration as f64 / TICKS;
                let _ = handle.emit_to(MAIN_WINDOW, SEEK, at);
            }
            Ok(())
        }))?;
        *app.state::<Self>()
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(controls);
        Ok(())
    }

    pub fn show(&self, next: Shown, cover: impl FnOnce() -> Option<Vec<u8>>) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(controls) = inner.as_ref() else {
            return;
        };
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if *shown == next {
            return;
        }
        let same_song = (
            &shown.id,
            &shown.title,
            &shown.artist,
            &shown.album,
            &shown.cover_url,
        ) == (
            &next.id,
            &next.title,
            &next.artist,
            &next.album,
            &next.cover_url,
        );
        if let Err(e) = apply(controls, &next, same_song, cover) {
            tracing::warn!("controles de mídia do Windows: {e}");
        }
        *shown = next;
    }
}

fn apply(
    controls: &SystemMediaTransportControls,
    next: &Shown,
    same_song: bool,
    cover: impl FnOnce() -> Option<Vec<u8>>,
) -> windows::core::Result<()> {
    if next.id.is_empty() {
        return controls.SetIsEnabled(false);
    }
    controls.SetIsEnabled(true)?;
    controls.SetPlaybackStatus(if next.playing {
        MediaPlaybackStatus::Playing
    } else {
        MediaPlaybackStatus::Paused
    })?;
    if !same_song {
        let display = controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(&next.title))?;
        music.SetArtist(&HSTRING::from(&next.artist))?;
        music.SetAlbumTitle(&HSTRING::from(&next.album))?;
        if let Some(bytes) = cover() {
            let stream = InMemoryRandomAccessStream::new()?;
            let writer = DataWriter::CreateDataWriter(&stream)?;
            writer.WriteBytes(&bytes)?;
            writer.StoreAsync()?.join()?;
            writer.DetachStream()?;
            stream.Seek(0)?;
            display.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        } else if !next.cover_url.is_empty() {
            let uri = Uri::CreateUri(&HSTRING::from(&next.cover_url))?;
            display.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&uri)?)?;
        }
        display.Update()?;
    }
    let line = SystemMediaTransportControlsTimelineProperties::new()?;
    line.SetStartTime(span(0.0))?;
    line.SetMinSeekTime(span(0.0))?;
    line.SetPosition(span(next.position.min(next.duration)))?;
    line.SetMaxSeekTime(span(next.duration))?;
    line.SetEndTime(span(next.duration))?;
    controls.UpdateTimelineProperties(&line)
}
