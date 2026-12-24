use tauri::http::{Request, Response, StatusCode};
use tauri::WebviewWindow;

const REFERRER: &str = "https://com.yimusic.desktop/";
const PAGE: &str = include_str!("youtube/index.html");
const STYLE: &str = include_str!("youtube/style.css");
const SCRIPT: &str = include_str!("youtube/player.js");
const POLICY: &str = "default-src 'none'; script-src 'self' https://www.youtube.com; \
    style-src 'self'; frame-src https://www.youtube.com; connect-src https://www.youtube.com; \
    base-uri 'none'; form-action 'none'; \
    frame-ancestors http://tauri.localhost http://localhost:1420";

pub fn serve(label: &str, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let found = match request.uri().path() {
        "/" => Some(("text/html; charset=utf-8", PAGE.to_owned())),
        "/style.css" => Some(("text/css; charset=utf-8", STYLE.to_owned())),
        "/player.js" => Some((
            "text/javascript; charset=utf-8",
            SCRIPT.replace("__APP_REFERRER__", REFERRER),
        )),
        _ => None,
    };
    let (status, mime, body) = match found {
        Some((mime, body)) if label == crate::MAIN_WINDOW => (StatusCode::OK, mime, body),
        Some(_) => (StatusCode::FORBIDDEN, "text/plain", String::new()),
        None => (StatusCode::NOT_FOUND, "text/plain", String::new()),
    };
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Content-Security-Policy", POLICY)
        .header("Referrer-Policy", "strict-origin-when-cross-origin")
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(body.into_bytes())
        .unwrap_or_default()
}

#[cfg(windows)]
pub fn identify(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_22, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    };
    use webview2_com::WebResourceRequestedEventHandler;
    use windows::core::{Interface, HSTRING};

    let result = window.with_webview(|view| {
        // SAFETY: chamadas COM na thread da janela, com objetos do próprio WebView.
        let run = || unsafe {
            let core = view.controller().CoreWebView2()?;
            core.cast::<ICoreWebView2_22>()?
                .AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &HSTRING::from("https://www.youtube.com/embed/*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?;
            let handler = WebResourceRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let request = args.Request()?;
                    let mut raw = windows::core::PWSTR::null();
                    request.Uri(&mut raw)?;
                    let uri = raw.to_string().unwrap_or_default();
                    windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast()));
                    if uri.starts_with("https://www.youtube.com/embed/") {
                        request
                            .Headers()?
                            .SetHeader(&HSTRING::from("Referer"), &HSTRING::from(REFERRER))?;
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            core.add_WebResourceRequested(&handler, &mut token)
        };
        if let Err(e) = run() {
            tracing::warn!("identificação no YouTube indisponível: {e}");
        }
    });
    if let Err(e) = result {
        tracing::warn!("identificação no YouTube indisponível: {e}");
    }
}

#[cfg(not(windows))]
pub fn identify(_: &WebviewWindow) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(label: &str, path: &str) -> Response<Vec<u8>> {
        let request = Request::builder()
            .uri(format!("http://yimusic-youtube.localhost{path}"))
            .body(Vec::new())
            .unwrap();
        serve(label, &request)
    }

    #[test]
    fn serves_only_the_player_page() {
        assert_eq!(get("main", "/").status(), StatusCode::OK);
        assert_eq!(get("main", "/outra").status(), StatusCode::NOT_FOUND);
        assert_eq!(get("downloader", "/").status(), StatusCode::FORBIDDEN);
        let script = String::from_utf8(get("main", "/player.js").into_body()).unwrap();
        assert!(script.contains(REFERRER) && !script.contains("__APP_REFERRER__"));
    }
}
