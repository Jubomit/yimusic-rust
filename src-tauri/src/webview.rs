pub(crate) const BROWSER_ARGS: &str =
    "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
    --disable-renderer-backgrounding --disable-features=msWebOOUI,msPdfOOUI";

#[cfg(windows)]
pub(crate) use native::on_webview;
pub(crate) use native::{execute_script, set_muted, set_visible};

const PLAYER_HOSTS: [&str; 6] = [
    "music.youtube.com",
    "www.youtube.com",
    "youtube.com",
    "accounts.youtube.com",
    "consent.youtube.com",
    "accounts.google.com",
];

pub(crate) fn is_player_url(scheme: &str, host: &str) -> bool {
    scheme == "https" && PLAYER_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

/// PLAYER-A9: o token do canal `window.__yimusic_<token>` vem do CSPRNG do
/// sistema; o `RandomState` (PID + relógio) fica só como último recurso.
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_ok() {
        return bytes.iter().map(|b| format!("{b:02x}")).collect();
    }
    fallback_token()
}

fn fallback_token() -> String {
    use std::hash::BuildHasher;
    let (a, b) = (
        std::collections::hash_map::RandomState::new(),
        std::collections::hash_map::RandomState::new(),
    );
    format!(
        "{:016x}{:016x}",
        a.hash_one(std::process::id()),
        b.hash_one(std::time::SystemTime::now())
    )
}

pub(crate) fn chrome_user_agent() -> String {
    let major = tauri::webview_version()
        .ok()
        .and_then(|v| v.split('.').next().map(str::to_owned))
        .unwrap_or_else(|| "133".into());
    format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
}

#[cfg(windows)]
mod native {
    use std::sync::mpsc;
    use std::time::Duration;

    use tauri::WebviewWindow;
    use webview2_com::ExecuteScriptCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::{Interface, HSTRING};

    pub fn on_webview<T: Send + 'static>(
        w: &WebviewWindow,
        f: impl FnOnce(&tauri::webview::PlatformWebview) -> windows::core::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        w.with_webview(move |pw| {
            let _ = tx.send(f(&pw).map_err(|e| e.to_string()));
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(|e| e.to_string())?
    }

    pub fn execute_script(w: &WebviewWindow, js: &str) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        let js = js.to_owned();
        w.with_webview(move |pw| {
            let run = || unsafe {
                let core = pw.controller().CoreWebView2()?;
                let tx2 = tx.clone();
                let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, json| {
                    let _ = tx2.send(hr.map(|_| json).map_err(|e| e.to_string()));
                    Ok(())
                }));
                core.ExecuteScript(&HSTRING::from(js), &handler)
            };
            if let Err(e) = run() {
                let _ = tx.send(Err(e.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?
    }

    pub fn set_visible(w: &WebviewWindow, visible: bool) {
        let result = w.with_webview(move |view| {
            // SAFETY: chamada COM na thread da janela, com o controlador do próprio WebView.
            if let Err(e) = unsafe { view.controller().SetIsVisible(visible) } {
                tracing::warn!("visibilidade do WebView: {e}");
            }
        });
        if let Err(e) = result {
            tracing::warn!("visibilidade do WebView: {e}");
        }
    }

    pub fn set_muted(w: &WebviewWindow, muted: bool) -> Result<(), String> {
        on_webview(w, move |pw| unsafe {
            let core: ICoreWebView2_8 = pw.controller().CoreWebView2()?.cast()?;
            core.SetIsMuted(muted)
        })
    }
}

#[cfg(not(windows))]
mod native {
    use tauri::WebviewWindow;

    pub fn set_visible(_: &WebviewWindow, _: bool) {}

    pub fn set_muted(_: &WebviewWindow, _: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn execute_script(_: &WebviewWindow, _: &str) -> Result<String, String> {
        Err("downloads só no Windows".into())
    }
}
