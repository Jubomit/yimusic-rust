use dioxus::prelude::*;
use serde_json::{json, Value};
use yimusic_types::{store_keys, StoreSetArgs, DEFAULT_THEME, THEMES};

use crate::bridge;

const THEME_MIRROR_KEY: &str = "yimusic_theme";

#[derive(Clone, Copy)]
pub struct ThemeCtx {
    pub theme: Signal<String>,
}

pub fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn apply(theme: &str) {
    if let Some(root) = crate::dom::document().and_then(|d| d.document_element()) {
        let _ = root.set_attribute("data-theme", theme);
    }
    if let Some(storage) = local_storage() {
        let _ = storage.set_item(THEME_MIRROR_KEY, theme);
    }
}

fn initial() -> String {
    local_storage()
        .and_then(|s| s.get_item(THEME_MIRROR_KEY).ok().flatten())
        .filter(|t| THEMES.contains(&t.as_str()))
        .unwrap_or_else(|| DEFAULT_THEME.to_owned())
}

pub fn new_ctx() -> ThemeCtx {
    ThemeCtx {
        theme: Signal::new(initial()),
    }
}

pub fn load_from_store(mut ctx: ThemeCtx, state: &serde_json::Map<String, Value>) {
    if let Some(saved) = state.get(store_keys::THEME).and_then(Value::as_str) {
        if THEMES.contains(&saved) {
            ctx.theme.set(saved.to_owned());
        }
    }
    apply(&ctx.theme.peek());
}

pub fn set_theme(mut ctx: ThemeCtx, next: &'static str) {
    if !THEMES.contains(&next) {
        return;
    }
    ctx.theme.set(next.to_owned());
    apply(next);
    spawn(async move {
        let args = StoreSetArgs {
            key: store_keys::THEME.to_owned(),
            value: json!(next),
        };
        let _ = bridge::invoke::<_, ()>("store_set", &args).await;
    });
}
