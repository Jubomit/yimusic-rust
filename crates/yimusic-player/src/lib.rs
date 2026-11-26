use serde::{Deserialize, Serialize};

const PRELOAD: &str = include_str!("preload.js");

pub fn script(token: &str) -> String {
    PRELOAD.replace("__YIMUSIC_TOKEN__", token)
}

/// PLAYER-A9: o comando vai como JSON do `serde_json` (literal JS válido),
/// com U+2028/U+2029 escapados para engines antigos; o token só entra no
/// nome da função se for alfanumérico ASCII.
pub fn command_js(token: &str, cmd: &serde_json::Value) -> String {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return String::new();
    }
    let json = serde_json::to_string(cmd)
        .unwrap_or_else(|_| "null".to_owned())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("window.__yimusic_{token}?.({json})")
}

pub const PLAYER_HOSTS: [&str; 6] = [
    "music.youtube.com",
    "www.youtube.com",
    "youtube.com",
    "accounts.youtube.com",
    "consent.youtube.com",
    "accounts.google.com",
];

pub fn is_player_url(scheme: &str, host: &str) -> bool {
    scheme == "https" && PLAYER_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

pub fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerState {
    pub video_id: String,
    pub playing: bool,
    pub current_time: f64,
    pub duration: f64,
    pub buffering: bool,
    pub ad: bool,
    pub ended: bool,
    pub unavailable: bool,
    pub error: String,
}

impl PlayerState {
    pub fn sanitize(mut self) -> Self {
        let num = |v: f64| if v.is_finite() && v >= 0.0 { v } else { 0.0 };
        if !is_video_id(&self.video_id) {
            self.video_id.clear();
        }
        self.current_time = num(self.current_time);
        self.duration = num(self.duration);
        self.error = self.error.chars().take(200).collect();
        self
    }
}

fn is_cookie_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.!#$%&'*+^`|~-".contains(&b))
}

fn is_cookie_value(value: &str) -> bool {
    value.len() <= 4096
        && value
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
}

pub fn parse_cookie_string(cookie: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in cookie.split(';').map(str::trim_start) {
        let Some(eq) = part.find('=').filter(|e| *e > 0) else {
            continue;
        };
        let (name, value) = (&part[..eq], &part[eq + 1..]);
        if !is_cookie_name(name) || !is_cookie_value(value) {
            continue;
        }
        out.push((name.to_owned(), value.to_owned()));
        if out.len() >= 80 {
            break;
        }
    }
    out
}

pub fn is_http_only_cookie_name(name: &str) -> bool {
    matches!(
        name,
        "SID"
            | "HSID"
            | "SSID"
            | "SIDCC"
            | "__Secure-1PSID"
            | "__Secure-3PSID"
            | "__Secure-1PSIDCC"
            | "__Secure-3PSIDCC"
    )
}

pub fn is_rotating_cookie_name(name: &str) -> bool {
    matches!(
        name,
        "__Secure-1PSIDTS" | "__Secure-3PSIDTS" | "__Secure-1PSIDCC" | "__Secure-3PSIDCC" | "SIDCC"
    )
}

pub fn apply_rotated_cookies(cookie: &str, rotated: &[(String, String)]) -> Option<String> {
    let mut pairs = parse_cookie_string(cookie);
    if pairs.is_empty() {
        return None;
    }
    let mut changed = false;
    for (name, value) in rotated {
        if !is_rotating_cookie_name(name) || value.is_empty() || !is_cookie_value(value) {
            continue;
        }
        match pairs.iter().position(|(n, _)| n == name) {
            Some(i) if pairs[i].1 != *value => {
                pairs[i].1 = value.clone();
                changed = true;
            }
            Some(_) => {}
            None if pairs.len() < 80 => {
                pairs.push((name.clone(), value.clone()));
                changed = true;
            }
            None => {}
        }
    }
    changed.then(|| {
        pairs
            .iter()
            .map(|(n, v)| format!("{n}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_gets_token() {
        let s = script("abc123");
        assert!(s.contains("\"abc123\""));
        assert!(!s.contains("__YIMUSIC_TOKEN__"));
        assert_eq!(
            command_js("t", &serde_json::json!({"type": "play"})),
            r#"window.__yimusic_t?.({"type":"play"})"#
        );
        // PLAYER-A9: token fora do formato não vira código; separadores de
        // linha Unicode saem escapados.
        assert_eq!(command_js("a);alert(1);(", &serde_json::json!({})), "");
        assert_eq!(
            command_js("t", &serde_json::json!({"v": "a\u{2028}b"})),
            "window.__yimusic_t?.({\"v\":\"a\\u2028b\"})"
        );
    }

    #[test]
    fn hosts() {
        assert!(is_player_url("https", "music.youtube.com"));
        assert!(is_player_url("https", "Accounts.Google.com"));
        assert!(!is_player_url("http", "music.youtube.com"));
        assert!(!is_player_url("https", "evil.com"));
        assert!(!is_player_url("https", "music.youtube.com.evil.com"));
    }

    #[test]
    fn state_is_sanitized() {
        let s = PlayerState {
            video_id: "bad id".into(),
            current_time: f64::NAN,
            duration: -3.0,
            error: "x".repeat(500),
            ..PlayerState::default()
        }
        .sanitize();
        assert_eq!(s.video_id, "");
        assert_eq!(s.current_time, 0.0);
        assert_eq!(s.duration, 0.0);
        assert_eq!(s.error.len(), 200);
        let raw: PlayerState = serde_json::from_str(
            r#"{"videoId":"BSTsnWoslP4","playing":true,"currentTime":12.5,"extra":1}"#,
        )
        .unwrap();
        assert_eq!(raw.sanitize().video_id, "BSTsnWoslP4");
    }

    #[test]
    fn cookie_parsing_drops_injection() {
        let pairs =
            parse_cookie_string("SID=abc; bad name=x; HSID=1; X=a;Path=/; Y=\"q\"; =v; Z=ok");
        let names: Vec<&str> = pairs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["SID", "HSID", "X", "Path", "Z"]);
        assert!(is_http_only_cookie_name("SID") && !is_http_only_cookie_name("SAPISID"));
        assert!(!is_http_only_cookie_name("__Secure-1PSIDTS"));
    }

    #[test]
    fn rotation_updates_only_rotating_names() {
        let vault = "SID=a; __Secure-1PSIDTS=old; SAPISID=s";
        let rotated = vec![
            ("__Secure-1PSIDTS".to_owned(), "new".to_owned()),
            ("__Secure-3PSIDTS".to_owned(), "n3".to_owned()),
            ("SID".to_owned(), "hijack".to_owned()),
            ("SIDCC".to_owned(), "bad;value".to_owned()),
        ];
        assert_eq!(
            apply_rotated_cookies(vault, &rotated).as_deref(),
            Some("SID=a; __Secure-1PSIDTS=new; SAPISID=s; __Secure-3PSIDTS=n3")
        );
        assert_eq!(
            apply_rotated_cookies(vault, &[("__Secure-1PSIDTS".into(), "old".into())]),
            None
        );
        assert_eq!(apply_rotated_cookies("", &rotated), None);
    }
}
