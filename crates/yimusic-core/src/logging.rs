use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_CHARS: usize = 64 * 1024;
const COOKIES: &str = r"SAPISID|APISID|SSID|HSID|SIDCC|SID|OSID|LSID|NID|LOGIN_INFO|__Secure-[13]PAPISID|__Secure-[13]PSID(?:CC|TS|RTS)?|__Secure-ENID|__Secure-YEC|__Host-[\w-]+|VISITOR_INFO1_LIVE|VISITOR_PRIVACY_METADATA|YSC|PREF|SOCS|__Secure-ROLLOUT_TOKEN|ROLLOUT_TOKEN";
const KEYS: &str = r"access_token|accessToken|refresh_token|refreshToken|id_token|idToken|token|authorization|password|passwd|passcode|pwd|pin|currentPin|newPin|current_pin|new_pin|otp|secret|api[_-]?key|key|sig|signature|lsig|pot|cookie|client_secret|code";
const KEY_PREFIX: &str = r"(?:[\w-]{0,40}[_-])?";

fn rules() -> &'static [(Regex, &'static str)] {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        let r = |p: &str| Regex::new(p).expect("regex de redação");
        vec![
            (r(r"(?i)(\b(?:authorization|cookie|set-cookie|x-goog-[\w-]{1,64}|x-youtube-[\w-]{1,64})\s*[:=]\s*)[^\r\n]+"), "${1}[REDACTED]"),
            (r(r#"(?i)("(?:set-cookie|cookie|authorization|proxy-authorization|x-goog-[\w-]{1,64}|x-youtube-[\w-]{1,64})"\s*:\s*)(\[[^\]]*\]|"[^"]*")"#), "${1}\"[REDACTED]\""),
            (r(r"(?i)\b(SAPISIDHASH|SAPISID1PHASH|SAPISID3PHASH)\s+[\w-]+"), "$1 [REDACTED]"),
            (r(r"(?i)\b(Bearer|Basic)\s+[\w.~+/=-]{8,}"), "$1 [REDACTED]"),
            (r(&format!(r#"(?i)\b({COOKIES})=[^;\s"',}}]+"#)), "$1=[REDACTED]"),
            (r(&format!(r#"(?i)("{KEY_PREFIX}(?:{KEYS})"\s*:\s*)"[^"]*""#)), "${1}\"[REDACTED]\""),
            (r(&format!(r#"(?i)(^|[^A-Za-z0-9])({KEY_PREFIX}(?:{KEYS})=)[^&\s"',;]+"#)), "$1${2}[REDACTED]"),
            (r(r"\bya29\.[\w-]{10,}"), "[REDACTED]"),
            (r(r"\b1//[\w-]{20,}"), "[REDACTED]"),
            (r(r#"(?i)(https?://[^\s?#"'<>]{1,1024})\?[^\s"'<>]*"#), "$1?[REDACTED]"),
        ]
    })
}

pub fn redact(input: &str) -> String {
    let mut text: String = if input.chars().count() > MAX_CHARS {
        input.chars().take(MAX_CHARS).collect::<String>() + "…[truncado]"
    } else {
        input.to_owned()
    };
    for (re, repl) in rules() {
        text = re.replace_all(&text, *repl).into_owned();
    }
    text
}

pub fn logs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs")
}

pub fn write(data_dir: &Path, source: &str, kind: &str, message: &str, stack: &str) {
    let dir = logs_dir(data_dir);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file = dir.join("dev-errors.log");
    if fs::metadata(&file).is_ok_and(|m| m.len() >= MAX_BYTES) {
        let _ = fs::rename(&file, dir.join("dev-errors.log.1"));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let clean = |s: &str, max: usize| crate::service::clean_text(s, max);
    let mut entry = format!(
        "[{now}] [{}] [{}]\n{}\n",
        clean(source, 20).to_uppercase(),
        clean(kind, 40),
        redact(message)
    );
    if !stack.is_empty() {
        entry.push_str(&redact(stack));
        entry.push('\n');
    }
    entry.push('\n');
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&file) {
        let _ = f.write_all(entry.as_bytes());
    }
}

pub fn wipe(data_dir: &Path) -> bool {
    let dir = logs_dir(data_dir);
    !dir.exists() || fs::remove_dir_all(dir).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        let s = redact(
            "Cookie: SAPISID=abc; SID=def\nset SAPISID=xyz; PREF=f1 Authorization: SAPISIDHASH 123_abc\n\
             {\"refresh_token\":\"1//0gabcdefghijklmnopqrstuvwxyz\",\"session_token\":\"zzz\"}\n\
             url https://rr1.googlevideo.com/videoplayback?sig=AAA&pot=BBB x?api_key=KKK ya29.a0AfH6SMBxyz",
        );
        for secret in [
            "abc", "def", "xyz", "f1", "123_abc", "1//0g", "zzz", "AAA", "BBB", "KKK", "ya29.a0",
        ] {
            assert!(!s.contains(secret), "vazou {secret}: {s}");
        }
        assert!(s.contains("https://rr1.googlevideo.com/videoplayback?[REDACTED]"));
        assert_eq!(redact("Falha ao baixar a faixa"), "Falha ao baixar a faixa");
    }

    #[test]
    fn redacts_form_secrets_and_codes() {
        let s = redact(
            "pin=123456 passcode=987654 otp=112233 pwd=segredo1 code=445566 \
             currentPin=778899 \"pin\":\"135790\" \"code\":\"246810\"",
        );
        for secret in [
            "123456", "987654", "112233", "segredo1", "445566", "778899", "135790", "246810",
        ] {
            assert!(!s.contains(secret), "vazou {secret}: {s}");
        }
        assert!(s.contains("pin=[REDACTED]"));
    }

    #[test]
    fn writes_rotates_and_wipes() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "frontend",
            "Panic",
            "erro com SID=segredo",
            "pilha",
        );
        let text = fs::read_to_string(dir.path().join("logs/dev-errors.log")).unwrap();
        assert!(
            text.contains("[FRONTEND] [Panic]")
                && text.contains("SID=[REDACTED]")
                && !text.contains("segredo")
        );
        fs::write(
            dir.path().join("logs/dev-errors.log"),
            vec![b'x'; MAX_BYTES as usize],
        )
        .unwrap();
        write(dir.path(), "backend", "Error", "novo", "");
        assert!(dir.path().join("logs/dev-errors.log.1").exists());
        assert!(fs::read_to_string(dir.path().join("logs/dev-errors.log"))
            .unwrap()
            .contains("novo"));
        assert!(wipe(dir.path()) && !dir.path().join("logs").exists());
    }
}
