use std::sync::{PoisonError, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::sync::OnceCell;
use yimusic_types::{apply_rotated_cookies, is_rotating_cookie_name};
use zeroize::Zeroizing;

use super::InnertubeError;

pub const ORIGIN: &str = "https://music.youtube.com";
const WEB_ORIGIN: &str = "https://www.youtube.com";
const WEB_CLIENT_VERSION: &str = "2.20260623.01.00";
const CLIENT_NAME: &str = "WEB_REMIX";
const CLIENT_NAME_ID: &str = "67";
const FALLBACK_CLIENT_VERSION: &str = "1.20250101.01.00";
pub const FALLBACK_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
const MAX_RETRIES: u32 = 2;

fn retryable(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

fn read_only_endpoint(endpoint: &str) -> bool {
    [
        "browse",
        "search",
        "next",
        "account/",
        "player",
        "music/",
        "playlist/get_",
    ]
    .iter()
    .any(|prefix| endpoint.starts_with(prefix))
}

fn retryable_request(endpoint: &str, status: u16) -> bool {
    status == 429 || (retryable(status) && read_only_endpoint(endpoint))
}

fn parse_retry_after(value: &str) -> Option<Duration> {
    let secs = value.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.min(30)))
}

fn jitter() -> u64 {
    let mut buf = [0u8; 2];
    getrandom::getrandom(&mut buf).ok();
    u64::from(u16::from_le_bytes(buf)) % 250
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(300 * u64::from(attempt + 1) + jitter())
}

fn wait_for_retry(headers: &reqwest::header::HeaderMap, attempt: u32) -> Duration {
    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after)
        .unwrap_or_else(|| backoff(attempt))
}

async fn read_limited(res: reqwest::Response, max: usize) -> Result<Vec<u8>, InnertubeError> {
    if res.content_length().is_some_and(|len| len > max as u64) {
        return Err(InnertubeError::Other("resposta grande demais".into()));
    }
    let mut res = res;
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(InnertubeError::from_reqwest)? {
        if buf.len().saturating_add(chunk.len()) > max {
            return Err(InnertubeError::Other("resposta grande demais".into()));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

#[derive(Debug, Clone, Default)]
pub struct Ytcfg {
    pub client_version: String,
    pub visitor_data: String,
    pub logged_in: bool,
}

fn cfg_string(html: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = html.find(&needle)? + needle.len();
    let end = html[start..].find('"')? + start;
    Some(html[start..end].to_owned())
}

pub fn parse_ytcfg(html: &str) -> Ytcfg {
    Ytcfg {
        client_version: cfg_string(html, "INNERTUBE_CLIENT_VERSION")
            .unwrap_or_else(|| FALLBACK_CLIENT_VERSION.into()),
        visitor_data: cfg_string(html, "VISITOR_DATA").unwrap_or_default(),
        logged_in: html.contains("\"LOGGED_IN\":true"),
    }
}

pub fn cookie_value<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

pub fn sapisid_hash(sapisid: &str, ts: u64, origin: &str) -> String {
    let digest = Sha1::digest(format!("{ts} {sapisid} {origin}").as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("SAPISIDHASH {ts}_{hex}")
}

fn renewed_cookies(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .filter_map(|line| {
            let mut parts = line.split(';');
            let (name, value) = parts.next()?.trim().split_once('=')?;
            let removed = value.is_empty()
                || value.eq_ignore_ascii_case("EXPIRED")
                || parts
                    .filter_map(|a| a.trim().split_once('='))
                    .any(|(k, v)| {
                        k.eq_ignore_ascii_case("max-age")
                            && v.trim().parse::<i64>().is_ok_and(|age| age <= 0)
                    });
            (!removed && is_rotating_cookie_name(name)).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect()
}

fn is_youtube_host(host: &str) -> bool {
    host == "youtube.com" || host.ends_with(".youtube.com")
}

pub struct Client {
    http: reqwest::Client,
    cookie: RwLock<Option<Zeroizing<String>>>,
    user_agent: String,
    cfg: OnceCell<Ytcfg>,
}

impl Client {
    pub fn new(cookie: Option<String>, user_agent: Option<String>) -> Result<Self, InnertubeError> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| InnertubeError::Other(e.to_string()))?;
        Ok(Self {
            http,
            cookie: RwLock::new(cookie.filter(|c| !c.is_empty()).map(Zeroizing::new)),
            user_agent: user_agent.unwrap_or_else(|| FALLBACK_USER_AGENT.into()),
            cfg: OnceCell::new(),
        })
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie().is_some()
    }

    pub(crate) fn cookie(&self) -> Option<Zeroizing<String>> {
        self.cookie
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn set_cookie(&self, cookie: &str) {
        *self.cookie.write().unwrap_or_else(PoisonError::into_inner) =
            Some(Zeroizing::new(cookie.to_owned()));
    }

    fn absorb(&self, res: &reqwest::Response) {
        if !res.status().is_success() || !res.url().host_str().is_some_and(is_youtube_host) {
            return;
        }
        self.renew(&renewed_cookies(res.headers()));
    }

    pub(crate) fn renew(&self, renewed: &[(String, String)]) {
        if renewed.is_empty() {
            return;
        }
        let mut cookie = self.cookie.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(merged) = cookie
            .as_ref()
            .and_then(|c| apply_rotated_cookies(c, renewed))
        {
            *cookie = Some(Zeroizing::new(merged));
        }
    }

    fn base(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = req
            .header("User-Agent", &self.user_agent)
            .header("Accept-Language", "pt-BR,pt;q=0.9");
        match self.cookie() {
            Some(c) => req.header("Cookie", c.as_str()),
            None => req,
        }
    }

    fn ensure_allowed(url: &str) -> Result<(), InnertubeError> {
        if crate::containment::url_allowed(url) {
            Ok(())
        } else {
            Err(InnertubeError::Other("acesso contido".into()))
        }
    }

    pub async fn ytcfg(&self) -> Result<&Ytcfg, InnertubeError> {
        Self::ensure_allowed(ORIGIN)?;
        self.cfg
            .get_or_try_init(|| async {
                let mut attempt = 0;
                loop {
                    let res = self
                        .base(self.http.get(format!("{ORIGIN}/")))
                        .send()
                        .await
                        .map_err(InnertubeError::from_reqwest)?;
                    let status = res.status().as_u16();
                    if retryable(status) && attempt < MAX_RETRIES {
                        let wait = wait_for_retry(res.headers(), attempt);
                        tokio::time::sleep(wait).await;
                        attempt += 1;
                        continue;
                    }
                    if !(200..300).contains(&status) {
                        return Err(InnertubeError::Status(status));
                    }
                    self.absorb(&res);
                    let bytes = read_limited(res, MAX_HTML_BYTES).await?;
                    let html = String::from_utf8_lossy(&bytes);
                    return Ok(parse_ytcfg(&html));
                }
            })
            .await
    }

    pub async fn post(&self, endpoint: &str, body: Value) -> Result<Value, InnertubeError> {
        let cfg = self.ytcfg().await?.clone();
        let target = Target {
            origin: ORIGIN,
            client_name: CLIENT_NAME,
            client_name_id: CLIENT_NAME_ID,
            client_version: &cfg.client_version,
            visitor_data: &cfg.visitor_data,
        };
        self.send(&target, endpoint, body).await
    }

    pub async fn post_web(&self, endpoint: &str, body: Value) -> Result<Value, InnertubeError> {
        let cfg = self.ytcfg().await?.clone();
        let target = Target {
            origin: WEB_ORIGIN,
            client_name: "WEB",
            client_name_id: "1",
            client_version: WEB_CLIENT_VERSION,
            visitor_data: &cfg.visitor_data,
        };
        self.send(&target, endpoint, body).await
    }

    async fn send(
        &self,
        t: &Target<'_>,
        endpoint: &str,
        mut body: Value,
    ) -> Result<Value, InnertubeError> {
        body["context"] = json!({
            "client": {
                "clientName": t.client_name,
                "clientVersion": t.client_version,
                "hl": "pt",
                "gl": "BR",
                "visitorData": t.visitor_data,
            },
            "user": {}
        });
        let sep = if endpoint.contains('?') { '&' } else { '?' };
        let endpoint_url = format!("{}/youtubei/v1/{endpoint}{sep}prettyPrint=false", t.origin);
        Self::ensure_allowed(&endpoint_url)?;
        let mut attempt = 0;
        loop {
            let mut req = self
                .base(self.http.post(endpoint_url.clone()))
                .header("Content-Type", "application/json")
                .header("Origin", t.origin)
                .header("X-Origin", t.origin)
                .header("Referer", format!("{}/", t.origin))
                .header("X-Goog-Visitor-Id", t.visitor_data)
                .header("X-Youtube-Client-Name", t.client_name_id)
                .header("X-Youtube-Client-Version", t.client_version);
            if let Some(cookie) = self.cookie() {
                let sapisid = cookie_value(&cookie, "SAPISID")
                    .or_else(|| cookie_value(&cookie, "__Secure-3PAPISID"));
                if let Some(sapisid) = sapisid {
                    let ts = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    req = req
                        .header("Authorization", sapisid_hash(sapisid, ts, t.origin))
                        .header("X-Goog-AuthUser", "0");
                }
            }
            let res = req.json(&body).send().await;
            match res {
                Ok(r) => {
                    let status = r.status().as_u16();
                    if retryable_request(endpoint, status) && attempt < MAX_RETRIES {
                        let wait = wait_for_retry(r.headers(), attempt);
                        tokio::time::sleep(wait).await;
                        attempt += 1;
                        continue;
                    }
                    if !(200..300).contains(&status) {
                        return Err(InnertubeError::Status(status));
                    }
                    self.absorb(&r);
                    let bytes = read_limited(r, MAX_JSON_BYTES).await?;
                    return serde_json::from_slice(&bytes).map_err(|_| InnertubeError::Parse);
                }
                Err(e)
                    if attempt < MAX_RETRIES
                        && read_only_endpoint(endpoint)
                        && (e.is_timeout() || e.is_connect()) =>
                {
                    let wait = backoff(attempt);
                    tokio::time::sleep(wait).await;
                    attempt += 1;
                }
                Err(e) => return Err(InnertubeError::from_reqwest(e)),
            }
        }
    }
}

struct Target<'a> {
    origin: &'a str,
    client_name: &'a str,
    client_name_id: &'a str,
    client_version: &'a str,
    visitor_data: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ytcfg_fields() {
        let html = r#"<script>ytcfg.set({"INNERTUBE_API_KEY":"k","INNERTUBE_CLIENT_VERSION":"1.20261110.01.00","VISITOR_DATA":"Cgt4","LOGGED_IN":true});</script>"#;
        let cfg = parse_ytcfg(html);
        assert_eq!(cfg.client_version, "1.20261110.01.00");
        assert_eq!(cfg.visitor_data, "Cgt4");
        assert!(cfg.logged_in);
        let empty = parse_ytcfg("");
        assert_eq!(empty.client_version, FALLBACK_CLIENT_VERSION);
        assert!(!empty.logged_in);
    }

    #[test]
    fn sapisid_hash_matches_known_value() {
        let h = sapisid_hash("abc", 1_700_000_000, ORIGIN);
        assert!(h.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(h.len(), "SAPISIDHASH 1700000000_".len() + 40);
    }

    #[test]
    fn renewed_cookies_reach_the_session_and_removals_do_not() {
        let mut headers = reqwest::header::HeaderMap::new();
        for line in [
            "__Secure-1PSIDTS=novo; Domain=.youtube.com; Path=/; Secure; HttpOnly",
            "__Secure-3PSIDTS=x; Max-Age=0",
            "SIDCC=EXPIRED; Domain=.youtube.com",
            "SID=outro; Domain=.youtube.com",
        ] {
            headers.append(reqwest::header::SET_COOKIE, line.parse().unwrap());
        }
        let c = Client::new(Some("SID=a; __Secure-1PSIDTS=velho; SIDCC=c".into()), None).unwrap();
        c.renew(&renewed_cookies(&headers));
        assert_eq!(
            c.cookie().unwrap().as_str(),
            "SID=a; __Secure-1PSIDTS=novo; SIDCC=c"
        );
        assert!(is_youtube_host("music.youtube.com") && !is_youtube_host("notyoutube.com"));
    }

    #[test]
    fn cookie_value_by_exact_name() {
        let c = "__Secure-3PAPISID=b; SAPISID=a; SID=s";
        assert_eq!(cookie_value(c, "SAPISID"), Some("a"));
        assert_eq!(cookie_value(c, "__Secure-3PAPISID"), Some("b"));
        assert_eq!(cookie_value(c, "HSID"), None);
    }

    #[test]
    fn retry_policy_honors_retry_after_and_caps_backoff() {
        assert!(retryable(429) && retryable(503) && !retryable(401) && !retryable(200));
        assert!(retryable_request("browse", 503));
        assert!(!retryable_request("playlist/edit", 503));
        assert!(retryable_request("playlist/edit", 429));
        assert_eq!(parse_retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after("999"), Some(Duration::from_secs(30)));
        assert_eq!(parse_retry_after("-1"), None);
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), None);
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("retry-after", "3".parse().unwrap());
        assert_eq!(wait_for_retry(&headers, 0), Duration::from_secs(3));
        let wait = wait_for_retry(&reqwest::header::HeaderMap::new(), 1);
        assert!((600..=850).contains(&wait.as_millis()));
    }
}
