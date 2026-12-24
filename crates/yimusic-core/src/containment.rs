pub use yimusic_types::containment::*;

fn is_private_url(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let under = |root: &str| {
        host.strip_suffix(root)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    under("youtube.com")
        || under("youtubei.googleapis.com")
        || under("googlevideo.com")
        || (host == "accounts.google.com" && url.path().to_ascii_lowercase().starts_with("/logout"))
}

pub fn url_allowed(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|u| YOUTUBE_PRIVATE_ENABLED || !is_private_url(&u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_hosts_are_recognized() {
        for url in [
            "https://music.youtube.com/",
            "https://www.youtube.com/youtubei/v1/browse",
            "https://youtubei.googleapis.com/youtubei/v1/player",
            "https://rr1---sn-x.googlevideo.com/videoplayback?x=1",
            "https://ACCOUNTS.google.com/Logout",
        ] {
            assert!(is_private_url(&reqwest::Url::parse(url).unwrap()), "{url}");
        }
        assert!(!url_allowed("não é url"));
    }

    #[test]
    fn official_and_unrelated_hosts_pass() {
        for url in [
            "https://www.googleapis.com/youtube/v3/playlists",
            "https://oauth2.googleapis.com/token",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://notyoutube.com/",
            "http://127.0.0.1:8080/audio",
        ] {
            assert!(url_allowed(url), "{url}");
        }
    }
}
