use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::Value;
use yimusic_types::{LyricLine, LyricsData};

const LRC_MAX_CHARS: usize = 512 * 1024;
const LRC_MAX_LINES: usize = 5000;
const LRCLIB_MAX_BYTES: usize = 512 * 1024;
const LRCLIB_TIMEOUT: Duration = Duration::from_secs(8);
/// CORE-07: teto da busca inteira (get exato, get limpo e search).
pub const LRCLIB_TOTAL_TIMEOUT: Duration = Duration::from_secs(10);

static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[]([^)\]]*)[)\]]").unwrap());
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)official|video|audio|lyric|letra|remaster|visuali[sz]er|\bhd\b|\b4k\b|\blive\b|clipe|\bmv\b|\bexplicit\b").unwrap()
});
static FEAT_PAREN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(?:feat\.?|ft\.|featuring|with)\s").unwrap());
static DASH_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+[-–—]\s+[^-–—]*\b(?:remaster(?:ed)?|single version|radio edit|mono|stereo|deluxe|version|edit)\b.*$").unwrap()
});
static FEAT_TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:feat\.?|ft\.|featuring)\s+.*$").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static ARTIST_SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:[,;&]|\s+x\s+|\s+vs\.?\s+|\s+(?:feat\.?|ft\.|featuring)\s+)\s*").unwrap()
});
static OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^[ \t]*\[offset:\s*([+-]?\d+)\s*\]").unwrap());
static STAMPS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^((?:\[\d+:\d+(?:\.\d+)?\])+)(.*)$").unwrap());
static STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d+):(\d+(?:\.\d+)?)\]").unwrap());

pub fn clean_title(title: &str) -> String {
    let original = title.trim();
    let t = PAREN.replace_all(original, |c: &regex::Captures| {
        let inner = &c[1];
        if NOISE.is_match(inner) || FEAT_PAREN.is_match(inner) {
            String::new()
        } else {
            c[0].to_owned()
        }
    });
    let t = DASH_SUFFIX.replace(&t, "");
    let t = FEAT_TAIL.replace(&t, "");
    let t = SPACES.replace_all(&t, " ").trim().to_owned();
    if t.is_empty() {
        original.to_owned()
    } else {
        t
    }
}

pub fn primary_artist(artist: &str) -> String {
    let original = artist.trim();
    let first = ARTIST_SPLIT.split(original).next().unwrap_or("").trim();
    if first.is_empty() {
        original.to_owned()
    } else {
        first.to_owned()
    }
}

pub fn pick_lyrics_result(results: &Value, duration: f64) -> Option<Value> {
    let list = results.as_array()?;
    let diff = |r: &Value| {
        let d = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        if duration > 0.0 && d > 0.0 {
            (d - duration).abs()
        } else {
            0.0
        }
    };
    let near: Vec<&Value> = list
        .iter()
        .filter(|r| r.is_object() && diff(r) <= 5.0)
        .collect();
    let best = |key: &str| {
        near.iter()
            .filter(|r| {
                r.get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            })
            .min_by(|a, b| diff(a).total_cmp(&diff(b)))
            .map(|r| (*r).clone())
    };
    best("syncedLyrics").or_else(|| best("plainLyrics"))
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// CORE-05: o `/api/get` devolve o primeiro registro com letra; sem esta
/// conferência, "Intro" ou "Home" de outro artista aparecia sincronizada.
/// Título e artista principal normalizados têm de bater (um contém o outro)
/// e a duração, quando as duas são conhecidas, diferir no máximo 5 s.
pub fn lyrics_record_matches(rec: &Value, title: &str, artist: &str, duration: f64) -> bool {
    let field = |k: &str| rec.get(k).and_then(Value::as_str).unwrap_or("");
    let close =
        |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a));
    let want_title = norm(&clean_title(title));
    let got_title = norm(&clean_title(field("trackName")));
    if !close(&want_title, &got_title) {
        return false;
    }
    let want_artist = norm(&primary_artist(artist));
    if !want_artist.is_empty() && !close(&want_artist, &norm(&primary_artist(field("artistName"))))
    {
        return false;
    }
    let got = rec.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    !(duration > 0.0 && got > 0.0 && (got - duration).abs() > 5.0)
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let text: String = lrc.chars().take(LRC_MAX_CHARS).collect();
    let offset = OFFSET
        .captures(&text)
        .and_then(|c| c[1].parse::<f64>().ok())
        .map(|ms| ms / 1000.0)
        .unwrap_or(0.0);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        if lines.len() >= LRC_MAX_LINES {
            break;
        }
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let Some(m) = STAMPS.captures(raw) else {
            continue;
        };
        let body = m[2].trim();
        let line_text = if body.is_empty() { "♪" } else { body };
        for s in STAMP.captures_iter(&m[1]) {
            let t = (s[1].parse::<f64>().unwrap_or(0.0) * 60.0
                + s[2].parse::<f64>().unwrap_or(0.0)
                - offset)
                .max(0.0);
            lines.push(LyricLine {
                time: (t * 100.0).round() / 100.0,
                text: line_text.to_owned(),
            });
        }
    }
    lines.truncate(LRC_MAX_LINES);
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

pub fn serialize_lrc(lines: &[LyricLine], title: &str, artist: &str, offset: f64) -> String {
    let shift = if offset.is_finite() { offset } else { 0.0 };
    let safe = |s: &str| s.replace(['\r', '\n', ']'], " ").trim().to_owned();
    let mut out = Vec::new();
    if !title.is_empty() {
        out.push(format!(
            "[ti:{}]",
            safe(title).chars().take(200).collect::<String>()
        ));
    }
    if !artist.is_empty() {
        out.push(format!(
            "[ar:{}]",
            safe(artist).chars().take(200).collect::<String>()
        ));
    }
    // CORE-03: ordena antes de cortar; o corte fica com o início da letra.
    let mut sorted: Vec<(f64, String)> = lines
        .iter()
        .map(|l| (if l.time.is_finite() { l.time } else { 0.0 }, safe(&l.text)))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    if sorted.len() > LRC_MAX_LINES {
        tracing::warn!(
            "letras: export cortado em {LRC_MAX_LINES} de {} linhas",
            sorted.len()
        );
        sorted.truncate(LRC_MAX_LINES);
    }
    for (time, text) in sorted {
        let cs = ((time - shift) * 100.0).round().max(0.0) as u64;
        out.push(format!(
            "[{:02}:{:02}.{:02}]{}",
            cs / 6000,
            (cs % 6000) / 100,
            cs % 100,
            text
        ));
    }
    if out.is_empty() {
        String::new()
    } else {
        out.join("\r\n") + "\r\n"
    }
}

pub fn plain_lines(text: &str) -> Vec<LyricLine> {
    text.split('\n')
        .enumerate()
        .map(|(i, t)| LyricLine {
            time: i as f64,
            text: t.strip_suffix('\r').unwrap_or(t).to_owned(),
        })
        .collect()
}

#[derive(Debug)]
pub enum LrclibError {
    RateLimited,
    Other(String),
}

impl std::fmt::Display for LrclibError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited => write!(f, "limite de consultas do LRCLIB"),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for LrclibError {}

pub struct Lrclib {
    http: reqwest::Client,
}

impl Lrclib {
    pub fn new() -> Result<Self, LrclibError> {
        let http = reqwest::Client::builder()
            .timeout(LRCLIB_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("YiMusic/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| LrclibError::Other(format!("cliente HTTP: {e}")))?;
        Ok(Self { http })
    }

    async fn call(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Option<Value>, LrclibError> {
        let query: Vec<(&str, String)> = params
            .iter()
            .filter(|(_, v)| !v.is_empty() && v != "0")
            .map(|(k, v)| (*k, v.chars().take(200).collect()))
            .collect();
        let url =
            reqwest::Url::parse_with_params(&format!("https://lrclib.net/api/{path}"), &query)
                .map_err(|e| LrclibError::Other(e.to_string()))?;
        let res = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| LrclibError::Other(e.to_string()))?;
        match res.status().as_u16() {
            404 => return Ok(None),
            429 => return Err(LrclibError::RateLimited),
            s if !(200..300).contains(&s) => {
                return Err(LrclibError::Other(format!("LRCLIB respondeu {s}")))
            }
            _ => {}
        }
        if res
            .content_length()
            .is_some_and(|l| l as usize > LRCLIB_MAX_BYTES)
        {
            return Err(LrclibError::Other("resposta grande demais".into()));
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|e| LrclibError::Other(e.to_string()))?;
        if bytes.len() > LRCLIB_MAX_BYTES {
            return Err(LrclibError::Other("resposta grande demais".into()));
        }
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| LrclibError::Other(e.to_string()))
    }

    pub async fn find(
        &self,
        title: &str,
        artist: &str,
        album: &str,
        duration: f64,
    ) -> Result<Option<LyricsData>, LrclibError> {
        let dur = if duration > 0.0 {
            duration.round().to_string()
        } else {
            String::new()
        };
        let cleaned_title = clean_title(title);
        let cleaned_artist = primary_artist(artist);
        let raw_artist = artist.split(',').next().unwrap_or("").trim().to_owned();
        let mut plain: Option<LyricsData> = None;
        let consider = |rec: Option<Value>, plain: &mut Option<LyricsData>| -> Option<LyricsData> {
            let rec = rec?;
            let synced = parse_lrc(
                rec.get("syncedLyrics")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            );
            if !synced.is_empty() {
                return Some(LyricsData {
                    synced: true,
                    lines: synced,
                });
            }
            if plain.is_none() {
                if let Some(p) = rec
                    .get("plainLyrics")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                {
                    *plain = Some(LyricsData {
                        synced: false,
                        lines: plain_lines(p),
                    });
                }
            }
            None
        };
        let mut failure: Option<LrclibError> = None;
        let steps = [
            vec![
                ("track_name", title.to_owned()),
                ("artist_name", raw_artist),
                ("album_name", album.to_owned()),
                ("duration", dur.clone()),
            ],
            vec![
                ("track_name", cleaned_title.clone()),
                ("artist_name", cleaned_artist.clone()),
                ("duration", dur.clone()),
            ],
        ];
        // CORE-07: um prazo só para as três etapas. Etapa que estoura conta
        // como falha, mas a letra simples já achada antes continua valendo.
        let deadline = tokio::time::Instant::now() + LRCLIB_TOTAL_TIMEOUT;
        let timed_out = || LrclibError::Other("tempo esgotado".into());
        let mut seen = Vec::new();
        for params in steps {
            if seen.contains(&params) {
                continue;
            }
            seen.push(params.clone());
            let got = tokio::time::timeout_at(deadline, self.call("get", &params))
                .await
                .unwrap_or_else(|_| Err(timed_out()));
            match got {
                Ok(rec) => {
                    let rec = rec.filter(|r| lyrics_record_matches(r, title, artist, duration));
                    if let Some(hit) = consider(rec, &mut plain) {
                        return Ok(Some(hit));
                    }
                }
                Err(LrclibError::RateLimited) => return Err(LrclibError::RateLimited),
                Err(e) => failure = Some(e),
            }
        }
        let search = tokio::time::timeout_at(
            deadline,
            self.call(
                "search",
                &[
                    ("track_name", cleaned_title),
                    ("artist_name", cleaned_artist),
                ],
            ),
        )
        .await
        .unwrap_or_else(|_| Err(timed_out()));
        let found = match search {
            // A busca também passa pela conferência do CORE-05.
            Ok(Some(Value::Array(list))) => pick_lyrics_result(
                &Value::Array(
                    list.into_iter()
                        .filter(|r| lyrics_record_matches(r, title, artist, duration))
                        .collect(),
                ),
                duration,
            ),
            Ok(Some(_)) => None,
            Ok(None) => None,
            Err(LrclibError::RateLimited) => return Err(LrclibError::RateLimited),
            Err(e) => {
                failure = Some(e);
                None
            }
        };
        if let Some(hit) = consider(found, &mut plain) {
            return Ok(Some(hit));
        }
        match (plain, failure) {
            (Some(p), _) => Ok(Some(p)),
            (None, Some(e)) => Err(e),
            (None, None) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn l(time: f64, text: &str) -> LyricLine {
        LyricLine {
            time,
            text: text.into(),
        }
    }

    #[test]
    fn clean_title_removes_noise() {
        assert_eq!(
            clean_title("Blinding Lights (Official Video)"),
            "Blinding Lights"
        );
        assert_eq!(clean_title("Song [Official Audio] (Lyric Video)"), "Song");
        assert_eq!(clean_title("Yesterday - Remastered 2009"), "Yesterday");
        assert_eq!(clean_title("Hello (feat. Someone)"), "Hello");
        assert_eq!(clean_title("Hello feat. Someone"), "Hello");
        assert_eq!(clean_title("Song - Radio Edit"), "Song");
    }

    #[test]
    fn clean_title_keeps_legit_parens() {
        assert_eq!(
            clean_title("(I Can't Get No) Satisfaction"),
            "(I Can't Get No) Satisfaction"
        );
        assert_eq!(clean_title("Run (Part 2)"), "Run (Part 2)");
        assert_eq!(clean_title("(Official Video)"), "(Official Video)");
        assert_eq!(clean_title(""), "");
    }

    #[test]
    fn primary_artist_rules() {
        assert_eq!(primary_artist("Artist A, Artist B"), "Artist A");
        assert_eq!(primary_artist("Artist A & Artist B"), "Artist A");
        assert_eq!(primary_artist("Artist A feat. Artist B"), "Artist A");
        assert_eq!(primary_artist("Artist A x Artist B"), "Artist A");
        assert_eq!(primary_artist("Alt-J"), "Alt-J");
        assert_eq!(primary_artist(""), "");
    }

    #[test]
    fn pick_result() {
        let a = json!({ "id": 1, "duration": 200, "syncedLyrics": "[00:01.00]a" });
        let b = json!({ "id": 2, "duration": 181, "syncedLyrics": "[00:01.00]b" });
        let c = json!({ "id": 3, "duration": 180, "plainLyrics": "texto" });
        assert_eq!(
            pick_lyrics_result(&json!([a, b, c]), 180.0).unwrap()["id"],
            2
        );
        assert_eq!(pick_lyrics_result(&json!([a, c]), 180.0).unwrap()["id"], 3);
        assert_eq!(pick_lyrics_result(&json!([a]), 180.0), None);
        assert_eq!(pick_lyrics_result(&json!([a]), 0.0).unwrap()["id"], 1);
        assert_eq!(pick_lyrics_result(&Value::Null, 180.0), None);
    }

    #[test]
    fn parse_lrc_stamps_and_offset() {
        assert_eq!(
            parse_lrc("[00:10.00][00:50.50]refrão\n[00:05.00]\n[ar:x]\n[00:20]fim"),
            vec![
                l(5.0, "♪"),
                l(10.0, "refrão"),
                l(20.0, "fim"),
                l(50.5, "refrão")
            ]
        );
        assert_eq!(
            parse_lrc("[offset:+1000]\n[00:00.50]a\n[00:10.00]b"),
            vec![l(0.0, "a"), l(9.0, "b")]
        );
        assert_eq!(parse_lrc("[offset:+500]\n[00:10.00]x")[0].time, 9.5);
    }

    #[test]
    fn parse_lrc_is_bounded_and_fast() {
        let t0 = std::time::Instant::now();
        parse_lrc(&("\n".repeat(200_000) + "[00:01.00]x"));
        assert!(t0.elapsed().as_millis() < 500);
        let big: String = (0..9000)
            .map(|i| format!("[00:{:02}.00]a\n", i % 60))
            .collect();
        assert!(parse_lrc(&big).len() <= 5000);
    }

    #[test]
    fn serialize_lrc_format() {
        assert_eq!(
            serialize_lrc(
                &[l(61.5, "refrão"), l(5.0, "intro")],
                "Faixa",
                "Artista",
                0.0
            ),
            "[ti:Faixa]\r\n[ar:Artista]\r\n[00:05.00]intro\r\n[01:01.50]refrão\r\n"
        );
        let lines = [l(10.0, "a"), l(0.4, "b"), l(120.0, "c")];
        assert_eq!(
            serialize_lrc(&lines, "", "", 1.0),
            "[00:00.00]b\r\n[00:09.00]a\r\n[01:59.00]c\r\n"
        );
        assert_eq!(
            serialize_lrc(&lines, "", "", -0.5),
            "[00:00.90]b\r\n[00:10.50]a\r\n[02:00.50]c\r\n"
        );
        assert_eq!(
            serialize_lrc(&[l(10.0, "a")], "", "", f64::NAN),
            "[00:10.00]a\r\n"
        );
        assert_eq!(
            serialize_lrc(&[l(9.999, "a\nb]c")], "", "", 0.0),
            "[00:10.00]a b c\r\n"
        );
        assert_eq!(serialize_lrc(&[], "", "", 0.0), "");
        // CORE-03: entrada fora de ordem acima do teto mantém as primeiras.
        let mut many: Vec<LyricLine> = (0..LRC_MAX_LINES + 10).map(|i| l(i as f64, "x")).collect();
        many.reverse();
        let out = serialize_lrc(&many, "", "", 0.0);
        assert_eq!(out.lines().count(), LRC_MAX_LINES);
        assert!(out.starts_with("[00:00.00]x"));
    }

    #[test]
    fn get_record_must_match_requested_track() {
        let rec = json!({"trackName": "Intro", "artistName": "Banda A", "duration": 90.0});
        assert!(lyrics_record_matches(&rec, "Intro", "Banda A", 91.0));
        assert!(lyrics_record_matches(
            &rec,
            "Intro (Remastered 2011)",
            "Banda A, Outro",
            0.0
        ));
        assert!(!lyrics_record_matches(&rec, "Intro", "Banda B", 90.0));
        assert!(!lyrics_record_matches(&rec, "Home", "Banda A", 90.0));
        assert!(!lyrics_record_matches(&rec, "Intro", "Banda A", 120.0));
        assert!(!lyrics_record_matches(
            &json!({"syncedLyrics": "[00:01.00]x"}),
            "Intro",
            "",
            0.0
        ));
    }

    /// CORE-01: a tela ativa a linha em `tempo + offset` (positivo = linha
    /// antes; `yimusic-ui` `active_index` com `current_time + offset`). O
    /// arquivo exportado com esse offset, lido de volta sem ajuste, tem de
    /// ativar a mesma linha no mesmo instante do player.
    #[test]
    fn export_round_trip_matches_screen_offset() {
        let lines = [l(5.0, "a"), l(10.0, "b"), l(20.0, "c"), l(31.25, "d")];
        let active = |ls: &[LyricLine], t: f64| ls.iter().rposition(|x| t >= x.time);
        for off in [-10.0, -2.5, -0.25, 0.0, 0.25, 1.0, 3.0, 10.0] {
            let back = parse_lrc(&serialize_lrc(&lines, "", "", off));
            assert_eq!(back.len(), lines.len(), "offset {off}");
            // Passo fora da grade de 0,01 s para nao cair exatamente na borda.
            let mut t = 0.013;
            while t < 45.0 {
                assert_eq!(
                    active(&back, t),
                    active(&lines, t + off),
                    "offset {off}, t {t}"
                );
                t += 0.05;
            }
        }
    }
}
