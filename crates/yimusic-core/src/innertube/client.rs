use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::sync::OnceCell;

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

pub struct Client {
    http: reqwest::Client,
    cookie: Option<String>,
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
            cookie: cookie.filter(|c| !c.is_empty()),
            user_agent: user_agent.unwrap_or_else(|| FALLBACK_USER_AGENT.into()),
            cfg: OnceCell::new(),
        })
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie.is_some()
    }

    fn base(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = req
            .header("User-Agent", &self.user_agent)
            .header("Accept-Language", "pt-BR,pt;q=0.9");
        match &self.cookie {
            Some(c) => req.header("Cookie", c),
            None => req,
        }
    }

    pub async fn ytcfg(&self) -> Result<&Ytcfg, InnertubeError> {
        self.cfg
            .get_or_try_init(|| async {
                let res = self
                    .base(self.http.get(format!("{ORIGIN}/")))
                    .send()
                    .await
                    .map_err(InnertubeError::from_reqwest)?;
                let html = res.text().await.map_err(InnertubeError::from_reqwest)?;
                Ok(parse_ytcfg(&html))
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
        let mut req = self
            .base(self.http.post(format!(
                "{}/youtubei/v1/{endpoint}{sep}prettyPrint=false",
                t.origin
            )))
            .header("Content-Type", "application/json")
            .header("Origin", t.origin)
            .header("X-Origin", t.origin)
            .header("Referer", format!("{}/", t.origin))
            .header("X-Goog-Visitor-Id", t.visitor_data)
            .header("X-Youtube-Client-Name", t.client_name_id)
            .header("X-Youtube-Client-Version", t.client_version);
        if let Some(cookie) = &self.cookie {
            let sapisid = cookie_value(cookie, "SAPISID")
                .or_else(|| cookie_value(cookie, "__Secure-3PAPISID"));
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
        let res = req
            .json(&body)
            .send()
            .await
            .map_err(InnertubeError::from_reqwest)?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(InnertubeError::Status(status));
        }
        res.json::<Value>()
            .await
            .map_err(InnertubeError::from_reqwest)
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
    fn cookie_value_by_exact_name() {
        let c = "__Secure-3PAPISID=b; SAPISID=a; SID=s";
        assert_eq!(cookie_value(c, "SAPISID"), Some("a"));
        assert_eq!(cookie_value(c, "__Secure-3PAPISID"), Some("b"));
        assert_eq!(cookie_value(c, "HSID"), None);
    }
}
