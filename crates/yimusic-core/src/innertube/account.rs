use serde_json::{json, Value};
use yimusic_types::Account;

use super::parse::text;
use super::{Client, InnertubeError};

pub fn is_premium_from_menu(menu: &Value) -> Option<bool> {
    let s = menu.to_string();
    let lower = s.to_lowercase();
    let usable = s.len() >= 1000
        && (lower.contains("compactlinkrenderer")
            || lower.contains("accountitem")
            || lower.contains("multipagemenu"));
    usable.then(|| lower.contains("premium_member_hub") || lower.contains("premium_benefits"))
}

pub fn header_profile(menu: &Value) -> Option<(String, String)> {
    let header = menu.pointer(
        "/actions/0/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer",
    )?;
    let name = header
        .get("accountName")
        .map(text)
        .filter(|n| !n.trim().is_empty())?;
    let avatar = header
        .pointer("/accountPhoto/thumbnails")
        .and_then(Value::as_array)
        .and_then(|l| l.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://"))
        .unwrap_or("")
        .to_owned();
    Some((name, avatar))
}

pub async fn fetch(client: &Client) -> Result<Option<Account>, InnertubeError> {
    let menu = client.post_web("account/account_menu", json!({})).await?;
    let Some((name, avatar)) = header_profile(&menu) else {
        return Ok(None);
    };
    Ok(Some(Account {
        is_connected: true,
        name,
        avatar,
        is_premium: is_premium_from_menu(&menu),
        ..Account::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(name: &str, extra: &str) -> Value {
        let filler = "compactLinkRenderer ".repeat(60);
        json!({"actions":[{"openPopupAction":{"popup":{"multiPageMenuRenderer":{
            "header":{"activeAccountHeaderRenderer":{
                "accountName":{"runs":[{"text":name}]},
                "accountPhoto":{"thumbnails":[{"url":"https://yt3.ggpht.com/a","width":108}]}}},
            "sections":[{"x": filler, "y": extra}]}}}}]})
    }

    #[test]
    fn reads_name_photo_and_plan() {
        let m = menu("Fulano", "");
        assert_eq!(
            header_profile(&m),
            Some(("Fulano".into(), "https://yt3.ggpht.com/a".into()))
        );
        assert_eq!(is_premium_from_menu(&m), Some(false));
        assert_eq!(
            is_premium_from_menu(&menu("Fulano", "FEpremium_member_hub")),
            Some(true)
        );
        assert_eq!(is_premium_from_menu(&json!({})), None);
        assert_eq!(header_profile(&menu("  ", "")), None);
    }
}
