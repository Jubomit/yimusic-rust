use std::rc::Rc;

use dioxus::prelude::*;
use serde_json::json;
use wasm_bindgen::JsCast;
use yimusic_types::{AppError, ArtistRef, PlaylistCard, PlaylistData, Track};

use crate::bridge;
use crate::cache::{self, use_ytm};
use crate::components::shared::{
    play_all, use_hero_accent, ArtistLink, AsyncState, CoverImage, EmptyState, MosaicCover, RowCtx,
    TrackToolbar, TracksHeader, VirtualTrackList,
};
use crate::icons::{self, Icon};
use crate::playlist_io;
use crate::state::{Nav, Player, Tab};
use crate::toast::{Kind, Toasts};
use crate::tracklist;
use crate::userdata::UserData;

const IMPORT_MAX_TRACKS: usize = 200;
/// IDEIAS-A7: M3U/JSON de playlist bem maior que isso não é uma playlist real.
const IMPORT_MAX_BYTES: usize = 2 * 1024 * 1024;
const IMPORT_INPUT: &str = "playlist-import-input";

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Idle,
    Confirm,
    Busy,
}

fn edit_error(e: &AppError, cookie_text: &str, fallback: &str) -> String {
    if e.needs_cookie {
        cookie_text.into()
    } else if e.offline {
        "Sem conexão com o YouTube Music".into()
    } else if e.message.is_empty() {
        fallback.into()
    } else {
        e.message.clone()
    }
}

/// Texto do estado vazio: álbum e playlist têm causas e ações diferentes.
fn empty_state_copy(is_album: bool) -> (&'static str, &'static str) {
    if is_album {
        (
            "Álbum sem faixas disponíveis",
            "O YouTube Music não retornou músicas para este álbum. Tente carregar de novo.",
        )
    } else {
        (
            "Playlist vazia",
            "Nenhuma música nesta playlist ainda. Busque faixas para adicionar por aqui.",
        )
    }
}

async fn import_file(title: String, toasts: Toasts) {
    let Some(input) = crate::dom::document()
        .and_then(|d| d.get_element_by_id(IMPORT_INPUT))
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return;
    };
    let file = input.files().and_then(|f| f.get(0));
    input.set_value("");
    let Some(file) = file else { return };
    // IDEIAS-A7: arquivo grande não é lido inteiro para a memória da UI.
    if file.size() > IMPORT_MAX_BYTES as f64 {
        toasts.show(
            format!(
                "Arquivo grande demais para importar (limite de {} KB).",
                IMPORT_MAX_BYTES / 1024
            ),
            Kind::Error,
        );
        return;
    }
    let text = wasm_bindgen_futures::JsFuture::from(file.text())
        .await
        .ok()
        .and_then(|v| v.as_string());
    let parsed = text.and_then(|t| {
        if t.trim_start().starts_with(['[', '{']) {
            playlist_io::parse_json(&t).ok()
        } else {
            Some(playlist_io::parse_m3u(&t))
        }
    });
    let Some((file_title, ids)) = parsed else {
        toasts.show(
            "Arquivo inválido: não foi possível ler como .m3u8 nem .json",
            Kind::Error,
        );
        return;
    };
    if ids.is_empty() {
        toasts.show("Nenhuma música reconhecida no arquivo", Kind::Error);
        return;
    }
    let new_title = if file_title.is_empty() {
        format!("{title} (importada)")
    } else {
        file_title
    };
    let take: Vec<String> = ids.iter().take(IMPORT_MAX_TRACKS).cloned().collect();
    match bridge::invoke::<_, String>(
        "ytm_playlist_create",
        &json!({ "title": new_title, "videoIds": take }),
    )
    .await
    {
        Ok(_) => {
            cache::invalidate("library");
            if ids.len() > take.len() {
                toasts.show(
                    format!(
                        "Playlist “{new_title}” criada com as primeiras {} de {} músicas (limite de {IMPORT_MAX_TRACKS} por importação)",
                        take.len(),
                        ids.len()
                    ),
                    Kind::Info,
                );
            } else {
                toasts.show(
                    format!("Playlist “{new_title}” criada com {} músicas", take.len()),
                    Kind::Success,
                );
            }
        }
        Err(e) => toasts.show(
            edit_error(
                &e,
                "Criar playlist exige conta conectada: reconecte pela janela do Google",
                "Não foi possível importar a playlist",
            ),
            Kind::Error,
        ),
    }
}

/// Formulário filho: o estado de digitação fica aqui, então cada tecla não
/// re-renderiza a playlist inteira nem refaz filtro/ordenação.
#[component]
fn PlaylistEditForm(
    playlist_id: String,
    initial_title: String,
    initial_desc: String,
    on_close: EventHandler<()>,
    on_saved: EventHandler<String>,
) -> Element {
    let toasts = use_context::<Toasts>();
    let mut edit_title = use_signal(|| initial_title);
    let mut edit_desc = use_signal(|| initial_desc);
    let mut edit_saving = use_signal(|| false);
    rsx! {
        form {
            class: "playlist-edit-form",
            "data-no-media-keys": "true",
            onsubmit: move |e| {
                e.prevent_default();
                let next_title = edit_title.peek().trim().to_owned();
                let next_desc = edit_desc.peek().trim().to_owned();
                if next_title.is_empty() || *edit_saving.peek() {
                    return;
                }
                edit_saving.set(true);
                let pid = playlist_id.clone();
                spawn(async move {
                    let args = json!({ "playlistId": pid.clone(), "title": next_title.clone(), "description": next_desc });
                    match bridge::invoke::<_, ()>("ytm_playlist_update", &args).await {
                        Ok(()) => {
                            cache::invalidate(&format!("playlist:{pid}"));
                            cache::invalidate("library");
                            on_saved.call(next_title);
                            on_close.call(());
                            toasts.show("Playlist atualizada", Kind::Success);
                        }
                        Err(e) => toasts.show(
                            edit_error(&e, "Reconecte pela janela do Google para editar playlists", "Não foi possível atualizar a playlist"),
                            Kind::Error,
                        ),
                    }
                    edit_saving.set(false);
                });
            },
            input {
                r#type: "text",
                value: "{edit_title}",
                oninput: move |e| edit_title.set(e.value()),
                placeholder: "Nome da playlist",
                "aria-label": "Nome da playlist",
                maxlength: "150",
                autofocus: true,
            }
            textarea {
                rows: "2",
                value: "{edit_desc}",
                oninput: move |e| edit_desc.set(e.value()),
                placeholder: "Descrição da playlist (opcional)",
                "aria-label": "Descrição da playlist",
                maxlength: "1000",
            }
            div { class: "playlist-edit-actions",
                button { r#type: "button", class: "btn btn--secondary am-btn", disabled: edit_saving(), onclick: move |_| on_close.call(()), "Cancelar" }
                button { r#type: "submit", class: "btn btn--primary am-btn", disabled: edit_title().trim().is_empty() || edit_saving(),
                    if edit_saving() { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } }
                    span { "Salvar alterações" }
                }
            }
        }
    }
}

#[component]
pub fn PlaylistDetailView(playlist: PlaylistCard) -> Element {
    let mut nav = use_context::<Nav>();
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let toasts = use_context::<Toasts>();
    let is_album = playlist.kind == "album";
    let (key, cmd, arg) = if is_album {
        (
            format!("album:{}", playlist.browse_id),
            "ytm_album",
            playlist.browse_id.clone(),
        )
    } else {
        (
            format!("playlist:{}", playlist.id),
            "ytm_playlist",
            playlist.id.clone(),
        )
    };
    let q = use_ytm::<PlaylistData>(Some(key), cmd, json!({ "id": arg }));
    let reload = q.reload;
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());
    let mut dedupe = use_signal(|| Step::Idle);
    let mut delete = use_signal(|| Step::Idle);
    let mut edit_open = use_signal(|| false);
    let mut importing = use_signal(|| false);

    let pd = q.data.clone();
    let pd_for_tracks = pd.clone();
    let tracks_memo = use_memo(use_reactive!(|pd_for_tracks| {
        Rc::new(
            pd_for_tracks
                .as_ref()
                .map(|d| d.tracks.clone())
                .unwrap_or_default(),
        )
    }));
    let visible_memo = use_memo(move || {
        let tracks = tracks_memo();
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&tracks, &query()),
            &sort(),
        ))
    });
    let tracks = tracks_memo();
    let visible = visible_memo();
    let playlist_id = pd
        .as_ref()
        .map(|d| d.id.clone())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| playlist.id.clone());
    let editable = !is_album && pd.as_ref().is_some_and(|d| d.editable);
    let title = pd
        .as_ref()
        .map(|d| d.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| playlist.title.clone());
    let cover = pd
        .as_ref()
        .map(|d| d.cover.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| playlist.cover.clone());
    let raw_desc = pd
        .as_ref()
        .map(|d| d.description.clone())
        .unwrap_or_default();
    let description = if raw_desc.is_empty() && !editable {
        playlist.subtitle.clone()
    } else {
        raw_desc.clone()
    };
    let duplicates = if editable {
        pd.as_ref().map_or(0, |d| d.duplicates)
    } else {
        0
    };
    let accent = use_hero_accent(
        cover.clone(),
        tracks.first().map(|t| t.color.clone()).unwrap_or_default(),
    );
    let album_artists: Vec<ArtistRef> = if is_album {
        tracks
            .iter()
            .find(|t| t.artists.iter().any(|a| !a.id.is_empty()))
            .map(|t| t.artists.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let row_ctx = editable.then(|| RowCtx {
        playlist_id: playlist_id.clone(),
    });
    let not_liked_list = playlist.id != "LM";
    let saved = !is_album && data.is_saved(&playlist_id);
    let is_private = data.is_private(&playlist.id);
    let mut style = String::new();
    if !accent.is_empty() {
        style.push_str(&format!("--hero-accent: {accent};"));
    }
    if !cover.is_empty() {
        style.push_str(&format!(
            "--hero-cover: {};",
            crate::components::shared::css_image_url(&cover)
        ));
    }

    let (v1, v2) = (visible.clone(), visible.clone());
    let q_text = query();
    let (pid1, pid2, pid3) = (
        playlist_id.clone(),
        playlist_id.clone(),
        playlist_id.clone(),
    );
    let (title2, title3) = (title.clone(), title.clone());
    let pl_for_save = PlaylistCard {
        id: playlist.id.clone(),
        kind: "playlist".into(),
        title: title.clone(),
        subtitle: playlist.subtitle.clone(),
        cover: cover.clone(),
        ..PlaylistCard::default()
    };
    let card_id = playlist.id.clone();
    let dedupe_step = dedupe();
    let delete_step = delete();
    let stats = if tracks.is_empty() {
        "YouTube Music".to_owned()
    } else {
        format!("{} músicas", tracks.len())
    };
    let dup_label = if duplicates > 1 {
        format!(", {duplicates} repetidas")
    } else {
        format!(", {duplicates} repetida")
    };

    rsx! {
        div { class: "playlist-detail-view", style: "{style}",
            div { class: "playlist-detail-hero",
                div { class: "detail-cover-box",
                    if !cover.is_empty() {
                        CoverImage { src: cover.clone(), alt: title.clone() }
                    } else if tracks.len() > 1 {
                        MosaicCover { tracks: tracks.clone(), alt: title.clone() }
                    }
                }
                div { class: "detail-meta",
                    span { class: "sr-only", if is_album { "Álbum" } else { "Playlist" } }
                    if !album_artists.is_empty() {
                        ArtistLink {
                            track: Track {
                                artist: album_artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                                artists: album_artists.clone(),
                                ..Track::default()
                            },
                            class: "detail-artist-link",
                        }
                    }
                    h1 { class: "detail-title", "{title}" }
                    if !description.is_empty() {
                        p { class: "detail-desc", "{description}" }
                    }
                    div { class: "detail-stats",
                        span { "{stats}" }
                        if duplicates > 0 {
                            span { class: "detail-duplicates", "{dup_label}" }
                        }
                    }
                    if pd.as_ref().is_some_and(|d| !d.complete) {
                        p { class: "detail-desc", role: "status",
                            "Leitura parcial da playlist; faixas no fim podem não aparecer."
                        }
                    }
                    div { class: "detail-actions-row",
                        if !visible.is_empty() {
                            button { r#type: "button", class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                                Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                                span { "Tocar" }
                            }
                            button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                                Icon { svg: icons::SHUFFLE, size: 18 }
                                span { "Aleatório" }
                            }
                            crate::components::shared::DownloadAllButton { tracks: visible.clone(), label: "“{title}”", done_word: "Baixada" }
                        }
                        if !editable && !is_album && !saved && not_liked_list {
                            button {
                                r#type: "button",
                                class: "btn btn--secondary btn--lg hero-shuffle-btn",
                                onclick: move |_| {
                                    let now_private = data.toggle_private(&card_id);
                                    toasts.show(
                                        if now_private { "Playlist privada: oculta no app" } else { "Playlist visível novamente" },
                                        Kind::Success,
                                    );
                                },
                                Icon { svg: if is_private { icons::UNLOCK } else { icons::LOCK }, size: 18 }
                                span { if is_private { "Tornar visível" } else { "Privar" } }
                            }
                        }
                        if !editable && !is_album && not_liked_list {
                            button { r#type: "button", class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| data.toggle_saved(&pl_for_save),
                                Icon { svg: if saved { icons::BOOKMARK_CHECK } else { icons::BOOKMARK_PLUS }, size: 18 }
                                span { if saved { "Salva da comunidade" } else { "Salvar na biblioteca" } }
                            }
                        }
                        if editable {
                            button {
                                r#type: "button",
                                class: "icon-btn hero-icon-btn",
                                title: "Editar",
                                "aria-label": "Editar playlist",
                                "aria-expanded": "{edit_open()}",
                                onclick: move |_| {
                                    delete.set(Step::Idle);
                                    edit_open.toggle();
                                },
                                Icon { svg: icons::PENCIL, size: 19 }
                            }
                            button {
                                r#type: "button",
                                class: "icon-btn hero-icon-btn",
                                title: "Excluir",
                                "aria-label": "Excluir playlist",
                                onclick: move |_| {
                                    edit_open.set(false);
                                    let next = if *delete.peek() == Step::Confirm { Step::Idle } else { Step::Confirm };
                                    delete.set(next);
                                },
                                Icon { svg: icons::TRASH2, size: 19 }
                            }
                            button {
                                r#type: "button",
                                class: "icon-btn hero-icon-btn",
                                title: "Importar",
                                "aria-label": "Importar playlist",
                                disabled: importing(),
                                onclick: move |_| {
                                    if let Some(el) = crate::dom::element_by_id(IMPORT_INPUT) {
                                        el.click();
                                    }
                                },
                                if importing() {
                                    Icon { svg: icons::LOADER2, size: 16, class: "animate-spin" }
                                } else {
                                    Icon { svg: icons::UPLOAD, size: 19 }
                                }
                            }
                            input {
                                id: IMPORT_INPUT,
                                r#type: "file",
                                accept: ".m3u8,.m3u,.json,audio/x-mpegurl,application/json",
                                style: "display: none;",
                                "aria-hidden": "true",
                                tabindex: "-1",
                                onchange: move |_| {
                                    if *importing.peek() {
                                        return;
                                    }
                                    importing.set(true);
                                    let title = title2.clone();
                                    spawn(async move {
                                        import_file(title, toasts).await;
                                        importing.set(false);
                                    });
                                },
                            }
                        }
                    }
                    if editable && edit_open() {
                        PlaylistEditForm {
                            playlist_id: pid1.clone(),
                            initial_title: title.clone(),
                            initial_desc: raw_desc.clone(),
                            on_close: move |_| edit_open.set(false),
                            on_saved: move |next_title| {
                                if let Some(p) = nav.playlist.write().as_mut() {
                                    p.title = next_title;
                                }
                            },
                        }
                    }
                    if editable && delete_step != Step::Idle {
                        div { class: "detail-dedupe-confirm", role: "alert",
                            span { "Excluir permanentemente “{title}” da sua conta do YouTube Music?" }
                            button { r#type: "button", class: "btn btn--secondary am-btn", disabled: delete_step == Step::Busy, onclick: move |_| delete.set(Step::Idle), "Cancelar" }
                            button {
                                r#type: "button",
                                class: "btn am-btn am-btn-danger-solid",
                                disabled: delete_step == Step::Busy,
                                onclick: move |_| {
                                    if *delete.peek() == Step::Busy {
                                        return;
                                    }
                                    delete.set(Step::Busy);
                                    let (pid, title) = (pid2.clone(), title3.clone());
                                    spawn(async move {
                                        match bridge::invoke::<_, ()>("ytm_playlist_delete", &json!({ "playlistId": pid })).await {
                                            Ok(()) => {
                                                cache::drop_cache(&format!("playlist:{pid}"));
                                                cache::invalidate("library");
                                                toasts.show(format!("Playlist “{title}” excluída"), Kind::Info);
                                                nav.playlist.set(None);
                                                nav.tab.set(Tab::Library);
                                            }
                                            Err(e) => {
                                                delete.set(Step::Idle);
                                                toasts.show(
                                                    edit_error(&e, "Reconecte pela janela do Google para excluir playlists", "Não foi possível excluir a playlist"),
                                                    Kind::Error,
                                                );
                                            }
                                        }
                                    });
                                },
                                if delete_step == Step::Busy { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } }
                                span { "Excluir playlist" }
                            }
                        }
                    }
                    if duplicates > 0 {
                        if dedupe_step == Step::Idle {
                            button { class: "btn detail-dedupe-btn", onclick: move |_| dedupe.set(Step::Confirm),
                                Icon { svg: icons::COPY_MINUS, size: 16 }
                                span { "Remover repetidas ({duplicates})" }
                            }
                        } else {
                            div { class: "detail-dedupe-confirm", role: "alert",
                                span { "Fica 1 cópia de cada música. Remover {duplicates} no YouTube Music?" }
                                button { class: "btn btn--secondary am-btn", disabled: dedupe_step == Step::Busy, onclick: move |_| dedupe.set(Step::Idle), "Cancelar" }
                                button {
                                    class: "btn am-btn am-btn-danger-solid",
                                    disabled: dedupe_step == Step::Busy,
                                    onclick: move |_| {
                                        dedupe.set(Step::Busy);
                                        let pid = pid3.clone();
                                        spawn(async move {
                                            match bridge::invoke::<_, usize>("ytm_playlist_dedupe", &json!({ "playlistId": pid })).await {
                                                Ok(0) => toasts.show("Nenhuma repetida", Kind::Success),
                                                Ok(1) => toasts.show("1 cópia repetida removida", Kind::Success),
                                                Ok(n) => toasts.show(format!("{n} cópias repetidas removidas"), Kind::Success),
                                                Err(e) => toasts.show(
                                                    if e.offline { "Sem conexão com o YouTube Music" } else { "Não foi possível remover as repetidas" },
                                                    Kind::Error,
                                                ),
                                            }
                                            dedupe.set(Step::Idle);
                                            cache::invalidate(&format!("playlist:{pid}"));
                                        });
                                    },
                                    if dedupe_step == Step::Busy { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } }
                                    span { "Remover" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "tracks-table-container",
                AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| reload.run(), list: true }
                if !q.loading && q.error.is_none() && pd.is_some() && tracks.is_empty() {
                    {
                        let (empty_title, empty_text) = empty_state_copy(is_album);
                        let action = if is_album {
                            ("Recarregar álbum".to_owned(), EventHandler::new(move |_| reload.run()))
                        } else {
                            ("Buscar músicas".to_owned(), EventHandler::new(move |_| nav.tab.set(Tab::Explore)))
                        };
                        rsx! {
                            EmptyState {
                                icon: if is_album { icons::DISC } else { icons::MUSIC },
                                title: "{empty_title}",
                                text: "{empty_text}",
                                action: Some(action),
                            }
                        }
                    }
                }
                if !tracks.is_empty() {
                    TrackToolbar {
                        query: q_text.clone(),
                        on_query: move |v| query.set(v),
                        sort: sort(),
                        on_sort: move |v| sort.set(v),
                        shown: visible.len(),
                        total: tracks.len(),
                    }
                    if visible.is_empty() {
                        EmptyState {
                            icon: icons::SEARCH_X,
                            title: "Nenhuma música encontrada",
                            text: "Nada em “{q_text.trim()}”. Tente outro título, artista ou álbum.",
                        }
                    }
                }
                if !visible.is_empty() {
                    div { class: "top-tracks-table",
                        TracksHeader {}
                        VirtualTrackList { tracks: visible.clone(), queue: visible.clone(), row_ctx }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_state_copy_is_specific_per_kind() {
        let (album_title, album_text) = empty_state_copy(true);
        assert!(album_title.contains("Álbum"));
        assert!(album_text.contains("álbum"));
        let (list_title, list_text) = empty_state_copy(false);
        assert_eq!(list_title, "Playlist vazia");
        assert!(list_text.contains("adicionar"));
        assert_ne!(album_title, list_title);
    }
}
