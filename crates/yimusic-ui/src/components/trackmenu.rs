use std::cell::RefCell;
use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde_json::json;
use wasm_bindgen::JsCast;
use yimusic_types::{
    is_local_id, AddOutcome, AppError, LibraryData, SearchResult, Track, PLAYLIST_PENDING_TTL_MS,
};

use crate::bridge;
use crate::cache::{self, use_ytm};
use crate::components::motion::{use_last, Presence};
use crate::components::nowplaying::next_rate;
use crate::components::shared::{
    fit_menu, menu_size, open_external, AsyncState, CoverImage, RowCtx,
};
use crate::dom::{self, Listener, ModalA11y};
use crate::icons::{self, Icon};
use crate::playlists::{is_own_playlist, Playlists};
use crate::state::{Nav, Player, QueueResult};
use crate::toast::{Kind, Toasts};
use crate::tracklist::{self, normalize};
use crate::userdata::UserData;

#[derive(Clone, PartialEq)]
struct MenuState {
    track: Track,
    x: f64,
    y: f64,
    flip_y: f64,
    ctx: Option<RowCtx>,
    now: bool,
}

#[derive(Clone, Copy)]
pub struct TrackMenuCtx {
    menu: Signal<Option<MenuState>>,
    add_to: Signal<Option<Track>>,
    replace: Signal<Option<(Track, RowCtx)>>,
}

impl TrackMenuCtx {
    pub fn new() -> Self {
        Self {
            menu: Signal::new(None),
            add_to: Signal::new(None),
            replace: Signal::new(None),
        }
    }

    pub fn open_now(mut self, track: &Track, e: &Event<MouseData>) {
        self.open_at(track, e, None);
        if let Some(m) = self.menu.write().as_mut() {
            m.now = true;
        }
    }

    pub fn open_at(mut self, track: &Track, e: &Event<MouseData>, ctx: Option<RowCtx>) {
        use dioxus::web::WebEventExt;
        if track.id.is_empty() {
            return;
        }
        let web = e.as_web_event();
        let (mut x, mut y) = (f64::from(web.client_x()), f64::from(web.client_y()));
        let mut flip_y = y;
        let context = web.type_() == "contextmenu";
        if context {
            web.prevent_default();
        }
        if !context || (x == 0.0 && y == 0.0) {
            let anchor = web
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .and_then(|el| el.closest("button, [role=button]").ok().flatten());
            if let Some(el) = anchor {
                let r = el.get_bounding_client_rect();
                x = r.left();
                y = r.bottom() + 4.0;
                flip_y = r.top() - 4.0;
            }
        }
        self.menu.set(Some(MenuState {
            track: track.clone(),
            x,
            y,
            flip_y,
            ctx,
            now: false,
        }));
    }

    pub fn open_add_to_playlist(mut self, track: &Track) {
        if !track.id.is_empty() {
            self.add_to.set(Some(track.clone()));
        }
    }
}

const TRACK_URL: &str = "https://music.youtube.com/watch?v=";

fn track_url(t: &Track) -> String {
    let id: String = js_sys::encode_uri_component(&t.id).into();
    format!("{TRACK_URL}{id}")
}

pub fn edit_error_text(e: &AppError, fallback: &str) -> String {
    if e.needs_cookie {
        "Entre pela janela do Google para editar playlists".into()
    } else if e.offline {
        "Sem conexão com o YouTube Music".into()
    } else {
        fallback.into()
    }
}

fn invalidate_after_pending(pid: String) {
    spawn_forever(async move {
        dom::sleep_ms(PLAYLIST_PENDING_TTL_MS as i32).await;
        cache::invalidate(&format!("playlist:{pid}"));
    });
}

fn remove_from_playlist(track: Track, pid: String, toasts: Toasts) {
    spawn_forever(async move {
        let args = json!({ "playlistId": pid, "videoId": track.id, "setVideoId": track.set_video_ids.last() });
        let res = bridge::invoke::<_, String>("ytm_playlist_remove", &args).await;
        cache::invalidate(&format!("playlist:{pid}"));
        match res {
            Ok(_) => {
                let many = track.copies.is_some_and(|c| c > 1);
                let (pid2, track2) = (pid.clone(), track.clone());
                toasts.show_action(
                    if many {
                        "Uma cópia removida da playlist"
                    } else {
                        "Removida da playlist"
                    },
                    Kind::Info,
                    "Desfazer",
                    move || {
                        let (pid, track) = (pid2.clone(), track2.clone());
                        spawn_forever(async move {
                            let args = json!({
                                "playlistId": pid.clone(),
                                "videoId": track.id.clone(),
                                "track": track.clone(),
                                "force": true
                            });
                            let res =
                                bridge::invoke::<_, AddOutcome>("ytm_playlist_add", &args).await;
                            cache::invalidate(&format!("playlist:{pid}"));
                            if res.is_ok() {
                                invalidate_after_pending(pid.clone());
                            }
                            if let Err(e) = res {
                                toasts.show(
                                    edit_error_text(&e, "Não foi possível adicionar de volta"),
                                    Kind::Error,
                                );
                            }
                        });
                    },
                );
            }
            Err(e) => {
                let fallback = if e.message.is_empty() {
                    "Não foi possível remover da playlist".to_owned()
                } else {
                    e.message.clone()
                };
                toasts.show(edit_error_text(&e, &fallback), Kind::Error);
            }
        }
    });
}

#[component]
fn TrackMenu(state: MenuState) -> Element {
    let mut ctx = use_context::<TrackMenuCtx>();
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let nav = use_context::<Nav>();
    let toasts = use_context::<Toasts>();
    let MenuState {
        track,
        x,
        y,
        flip_y,
        ctx: row,
        now,
    } = state;
    let connected = *player.connected.read();
    let mut pos = use_signal(|| (x, y));
    let liked = data.is_liked(&track.id);
    let heart_fill = if liked { "currentColor" } else { "none" };
    let artist = track.artists.iter().find(|a| !a.id.is_empty()).cloned();
    let playlists = use_context::<Playlists>();
    let taken = track.clone();
    let in_playlist = row
        .as_ref()
        .filter(|r| is_own_playlist(&r.playlist_id))
        .map(|r| r.playlist_id.clone());
    let editable = row.filter(|r| connected && !is_own_playlist(&r.playlist_id));

    let listeners = use_hook(move || {
        let opener = dom::document().and_then(|d| d.active_element());
        let mut close = move || ctx.menu.set(None);
        let mut ls: Vec<Listener> = Vec::new();
        ls.extend(Listener::window("keydown", true, move |e| {
            let Some(k) = e.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            let key = k.key();
            if key == "Escape" {
                e.stop_propagation();
                ctx.menu.set(None);
                return;
            }
            if key == "Tab" {
                ctx.menu.set(None);
                return;
            }
            let Some(doc) = dom::document() else { return };
            let Ok(nodes) = doc.query_selector_all(".track-menu [role=\"menuitem\"]") else {
                return;
            };
            let items: Vec<web_sys::HtmlElement> = (0..nodes.length())
                .filter_map(|i| nodes.item(i)?.dyn_into().ok())
                .collect();
            if items.is_empty() {
                return;
            }
            let active = doc.active_element();
            let at = items.iter().position(|el| {
                active
                    .as_ref()
                    .is_some_and(|a| a == el.unchecked_ref::<web_sys::Element>())
            });
            let n = items.len();
            let next = match key.as_str() {
                "ArrowDown" => at.map_or(0, |i| (i + 1) % n),
                "ArrowUp" => at.map_or(n - 1, |i| (i + n - 1) % n),
                "Home" => 0,
                "End" => n - 1,
                _ => return,
            };
            e.prevent_default();
            e.stop_propagation();
            let _ = items[next].focus();
        }));
        ls.extend(Listener::window("pointerdown", true, move |e| {
            if !dom::event_inside(&e, ".track-menu") {
                ctx.menu.set(None);
            }
        }));
        for name in ["resize", "blur"] {
            ls.extend(Listener::window(name, false, move |_| close()));
        }
        ls.extend(Listener::window("scroll", true, move |_| {
            ctx.menu.set(None)
        }));
        Rc::new(RefCell::new((ls, opener)))
    });
    use_drop(move || {
        let mut l = listeners.borrow_mut();
        l.0.clear();
        if let Some(el) =
            l.1.take()
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            if el.is_connected() {
                let _ = el.focus();
            }
        }
    });

    let mut close = move || ctx.menu.set(None);
    let (t1, t2, t3, t4, t5, t6, t7, t8, t9) = (
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
        track.clone(),
    );
    let (left, top) = pos();
    let many = track.copies.is_some_and(|c| c > 1);
    let dl = use_context::<crate::downloads::Downloads>();
    let (dl_downloaded, dl_queued) = (dl.is_downloaded(&track.id), dl.is_queued(&track.id));
    let td = track.clone();
    let local = use_context::<crate::local::Local>();
    let gone = track.clone();
    let on_disk = is_local_id(&track.id);
    let rate = *player.rate.read();
    let saved = on_disk || player.links.list.read().iter().any(|t| t.id == track.id);
    rsx! {
        div {
            class: "track-menu",
            role: "menu",
            "aria-label": "Ações de {track.title}",
            "data-no-media-keys": "true",
            style: "left: {left}px; top: {top}px; transform-origin: {x - left}px {y - top}px;",
            oncontextmenu: move |e| e.prevent_default(),
            onmounted: move |e| {
                use dioxus::web::WebEventExt;
                let el: web_sys::Element = e.as_web_event();
                let (w, h) = menu_size(&el);
                pos.set(fit_menu(x, y, flip_y, w, h));
                if let Ok(Some(first)) = el.query_selector("[role=\"menuitem\"]") {
                    if let Ok(first) = first.dyn_into::<web_sys::HtmlElement>() {
                        let _ = first.focus();
                    }
                }
            },
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    match player.play_next(&t1) {
                        QueueResult::Current => toasts.show("Essa faixa já está tocando", Kind::Info),
                        QueueResult::Ok => toasts.show("Toca a seguir", Kind::Success),
                        QueueResult::Exists => {}
                    }
                },
                Icon { svg: icons::SKIP_FORWARD, size: 18 }
                span { "Tocar a seguir" }
            }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    match player.add_to_queue(&t2) {
                        QueueResult::Current => toasts.show("Essa faixa já está tocando", Kind::Info),
                        QueueResult::Exists => toasts.show("Já está na fila", Kind::Info),
                        QueueResult::Ok => toasts.show("Adicionada à fila", Kind::Success),
                    }
                },
                Icon { svg: icons::LIST_END, size: 18 }
                span { "Adicionar à fila" }
            }
            if connected && !on_disk {
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    player.start_radio(t3.clone());
                },
                Icon { svg: icons::RADIO, size: 18 }
                span { "Iniciar rádio a partir desta faixa" }
            }
            }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    ctx.add_to.set(Some(t4.clone()));
                },
                Icon { svg: icons::LIST_PLUS, size: 18 }
                span { "Adicionar à playlist" }
            }
            if let Some(playlist_id) = in_playlist {
                button { r#type: "button", role: "menuitem", id: "menu-take",
                    onclick: move |_| {
                        close();
                        playlists.take(&playlist_id, &taken.id);
                    },
                    Icon { svg: icons::LIST_MINUS, size: 18 }
                    span { "Tirar desta playlist" }
                }
            }
            if let Some(row) = editable {
                {
                    let r2 = row.clone();
                    rsx! {
                        button { r#type: "button", role: "menuitem",
                            onclick: move |_| {
                                close();
                                ctx.replace.set(Some((t5.clone(), row.clone())));
                            },
                            Icon { svg: icons::ARROW_LEFT_RIGHT, size: 16 }
                            span { "Substituir música…" }
                        }
                        button { r#type: "button", role: "menuitem",
                            onclick: move |_| {
                                close();
                                remove_from_playlist(t6.clone(), r2.playlist_id.clone(), toasts);
                            },
                            Icon { svg: icons::LIST_MINUS, size: 16 }
                            span { if many { "Remover uma cópia" } else { "Remover desta playlist" } }
                        }
                    }
                }
            }
            if let Some(a) = artist.filter(|_| connected) {
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        close();
                        nav.open_artist(&a);
                    },
                    Icon { svg: icons::USER_ROUND, size: 16 }
                    span { "Ir para o artista" }
                }
            }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    data.toggle_like(&t7);
                },
                Icon { svg: icons::HEART, size: 18, fill: heart_fill }
                span { if liked { "Remover das curtidas" } else { "Curtir" } }
            }
            if saved {
                    button { r#type: "button", role: "menuitem", id: "menu-forget",
                        onclick: move |_| {
                            close();
                            if is_local_id(&gone.id) {
                                local.remove(&gone);
                            } else {
                                player.links.remove(&gone.id);
                            }
                        },
                        Icon { svg: icons::TRASH2, size: 18 }
                        span { if on_disk { "Tirar da biblioteca" } else { "Tirar da lista" } }
                    }
            }
            if dl_downloaded {
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        close();
                        dl.remove(td.id.clone(), td.title.clone());
                    },
                    Icon { svg: icons::TRASH2, size: 18 }
                    span { "Remover dos downloads" }
                }
            } else if dl_queued {
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        close();
                        dl.cancel(td.id.clone());
                    },
                    Icon { svg: icons::X, size: 16 }
                    span { "Cancelar download" }
                }
            } else if yimusic_types::containment::YOUTUBE_DOWNLOADS_ENABLED && connected && !on_disk {
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        close();
                        dl.download(td.clone(), false);
                    },
                    Icon { svg: icons::DOWNLOAD, size: 16 }
                    span { "Baixar para ouvir offline" }
                }
            }
            if now && !*player.video_open.read() {
                div { class: "track-menu-sep", role: "separator" }
                button { r#type: "button", role: "menuitem", id: "menu-mini",
                    onclick: move |_| {
                        close();
                        player.show_now_playing.set(false);
                        crate::components::miniplayer::set_mini(player, true);
                    },
                    Icon { svg: icons::PICTURE_IN_PICTURE2, size: 18 }
                    span { "Mini player" }
                }
                button { r#type: "button", role: "menuitem", id: "menu-visualizer",
                    onclick: move |_| {
                        close();
                        player.show_now_playing.set(false);
                        player.show_visualizer.set(true);
                    },
                    Icon { svg: icons::ACTIVITY, size: 18 }
                    span { "Espectro" }
                }
                button { r#type: "button", role: "menuitem", id: "menu-rate",
                    "aria-label": "Velocidade {rate}×, clique para mudar",
                    onclick: move |_| player.set_rate(next_rate(rate)),
                    Icon { svg: icons::CLOCK, size: 18 }
                    span { "Velocidade: {rate}×" }
                }
            }
            if !on_disk {
            div { class: "track-menu-sep", role: "separator" }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    let url = track_url(&t8);
                    spawn_forever(async move {
                        let ok = dom::copy_text(&url).await;
                        toasts.show(
                            if ok { "Link copiado" } else { "Não foi possível copiar o link" },
                            if ok { Kind::Success } else { Kind::Error },
                        );
                    });
                },
                Icon { svg: icons::LINK2, size: 18 }
                span { "Copiar link" }
            }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    close();
                    open_external(track_url(&t9));
                },
                Icon { svg: icons::EXTERNAL_LINK, size: 18 }
                span { "Abrir no YouTube Music" }
            }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Duplicate<T: Clone + PartialEq> {
    target: T,
    version: bool,
    existing_title: String,
    existing_cover: String,
    existing_set_video_id: String,
}

fn dup_from<T: Clone + PartialEq>(target: T, e: &AppError) -> Duplicate<T> {
    let existing = e.existing_track.as_deref();
    Duplicate {
        target,
        version: e.version,
        existing_title: e.existing_title.clone(),
        existing_cover: existing.map(|t| t.cover.clone()).unwrap_or_default(),
        existing_set_video_id: existing.map(|t| t.set_video_id.clone()).unwrap_or_default(),
    }
}

fn existing_suffix(title: &str) -> String {
    if title.is_empty() {
        String::new()
    } else {
        format!(" (“{title}”)")
    }
}

const ADD_DIALOG: &str = "add-to-playlist-dialog";

#[component]
fn AddToPlaylistModal(track: Track) -> Element {
    let mut ctx = use_context::<TrackMenuCtx>();
    let data = use_context::<UserData>();
    let toasts = use_context::<Toasts>();
    let nav = use_context::<Nav>();
    let mut busy = use_signal(|| None::<String>);
    let mut duplicate = use_signal(|| None::<Duplicate<yimusic_types::PlaylistCard>>);
    let mut creating = use_signal(|| false);
    let mut new_name = use_signal(String::new);
    let mut filter = use_signal(String::new);
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let q = use_ytm::<LibraryData>(Some("library".into()), "ytm_library", json!({}));
    let playlists = use_context::<Playlists>();
    let own = playlists.list.read().clone();
    let own_track = track.clone();
    let mut close = move || ctx.add_to.set(None);

    let all: Vec<yimusic_types::PlaylistCard> = q
        .data
        .as_ref()
        .map(|d| {
            d.playlists
                .iter()
                .filter(|p| {
                    p.kind == "playlist" && p.id.starts_with("PL") && !data.is_private(&p.id)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let fq = normalize(filter().trim());
    let shown: Vec<_> = all
        .iter()
        .filter(|p| fq.is_empty() || normalize(&p.title).contains(&fq))
        .cloned()
        .collect();
    let is_busy = busy().is_some();
    let vid = track.id.clone();
    let add_track = track.clone();

    let pick = move |pl: yimusic_types::PlaylistCard, force: bool| {
        if busy.peek().is_some() {
            return;
        }
        busy.set(Some(pl.id.clone()));
        let vid = vid.clone();
        let track = add_track.clone();
        spawn(async move {
            let args = json!({
                "playlistId": pl.id.clone(),
                "videoId": vid.clone(),
                "track": track.clone(),
                "force": force
            });
            match bridge::invoke::<_, AddOutcome>("ytm_playlist_add", &args).await {
                Ok(outcome) => {
                    cache::invalidate(&format!("playlist:{}", pl.id));
                    // IDEIAS-A5: contagem e ordem da biblioteca/sidebar mudaram.
                    cache::invalidate("library");
                    invalidate_after_pending(pl.id.clone());
                    let AddOutcome {
                        listed_video_id,
                        listed_as,
                        ..
                    } = outcome;
                    let message = if let Some(listed) = listed_as {
                        format!("Adicionada a \"{}\" como \"{}\"", pl.title, listed.title)
                    } else if listed_video_id != vid {
                        format!("Adicionada a \"{}\" como outra versão", pl.title)
                    } else {
                        format!("Adicionada a \"{}\"", pl.title)
                    };
                    toasts.show(message, Kind::Success);
                    busy.set(None);
                    ctx.add_to.set(None);
                }
                Err(e) => {
                    busy.set(None);
                    cache::invalidate(&format!("playlist:{}", pl.id));
                    if e.duplicate {
                        duplicate.set(Some(dup_from(pl, &e)));
                    } else {
                        let fallback = format!("Não foi possível adicionar a \"{}\"", pl.title);
                        let message = if e.code == "unconfirmed" && !e.message.is_empty() {
                            e.message.clone()
                        } else {
                            edit_error_text(&e, &fallback)
                        };
                        toasts.show(message, Kind::Error);
                    }
                }
            }
        });
    };
    let mut pick_dup = pick.clone();
    let vid2 = track.id.clone();
    let create = move |e: FormEvent| {
        e.prevent_default();
        let title = new_name.peek().trim().to_owned();
        if title.is_empty() || busy.peek().is_some() {
            return;
        }
        busy.set(Some("new".into()));
        let vid = vid2.clone();
        spawn(async move {
            let args = json!({ "title": title, "videoIds": [vid] });
            match bridge::invoke::<_, String>("ytm_playlist_create", &args).await {
                Ok(_) => {
                    cache::invalidate("library");
                    toasts.show(format!("Playlist \"{title}\" criada"), Kind::Success);
                    busy.set(None);
                    ctx.add_to.set(None);
                }
                Err(e) => {
                    busy.set(None);
                    toasts.show(
                        edit_error_text(&e, "Não foi possível criar a playlist"),
                        Kind::Error,
                    );
                }
            }
        });
    };

    rsx! {
        div { class: "modal-backdrop atp-backdrop", onclick: move |_| close(),
            div {
                id: ADD_DIALOG,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Adicionar à playlist",
                "data-no-media-keys": "true",
                class: "modal-card atp-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(ADD_DIALOG, move || ctx.add_to.set(None)))),
                div { class: "atp-header",
                    div { class: "atp-header-title",
                        Icon { svg: icons::LIST_PLUS, size: 18 }
                        h3 { "Adicionar à playlist" }
                    }
                    button { class: "icon-btn icon-btn--close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "atp-track",
                    CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: "atp-track-cover" }
                    div { class: "atp-track-info",
                        span { class: "atp-track-title", "{track.title}" }
                        span { class: "atp-track-artist", "{track.artist}" }
                    }
                }
                if let Some(dup) = duplicate() {
                    div { class: "atp-confirm", role: "alert",
                        if !dup.existing_cover.is_empty() || !dup.existing_title.is_empty() {
                            div { class: "atp-track",
                                CoverImage {
                                    src: dup.existing_cover.clone(),
                                    alt: dup.existing_title.clone(),
                                    class: "atp-track-cover"
                                }
                                div { class: "atp-track-info",
                                    span { class: "atp-track-title", "{dup.existing_title}" }
                                }
                            }
                        }
                        p {
                            if dup.version {
                                "Outra versão desta música já está em "
                            } else {
                                "Esta música já está em "
                            }
                            strong { "\"{dup.target.title}\"" }
                            ". Adicionar mesmo assim?"
                        }
                        div { class: "atp-confirm-actions",
                            button { class: "btn btn--secondary am-btn", disabled: is_busy, onclick: move |_| duplicate.set(None), "Cancelar" }
                            button {
                                class: "btn btn--secondary am-btn",
                                disabled: is_busy || dup.existing_set_video_id.is_empty(),
                                onclick: move |_| {
                                    if let Some(dup) = duplicate() {
                                        nav.open_playlist_highlight(dup.target, dup.existing_set_video_id);
                                        ctx.add_to.set(None);
                                    }
                                },
                                "Mostrar na playlist"
                            }
                            button {
                                class: "btn am-btn am-btn-danger-solid",
                                disabled: is_busy,
                                onclick: move |_| pick_dup(dup.target.clone(), true),
                                if is_busy { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } }
                                span { "Adicionar de novo" }
                            }
                        }
                    }
                } else {
                    if creating() {
                        form { class: "atp-new-form", onsubmit: create,
                            input {
                                autofocus: true,
                                "data-autofocus": "true",
                                r#type: "text",
                                maxlength: "150",
                                placeholder: "Nome da nova playlist",
                                value: "{new_name}",
                                oninput: move |e| new_name.set(e.value()),
                                "aria-label": "Nome da nova playlist",
                            }
                            button { r#type: "button", class: "btn btn--secondary am-btn", disabled: is_busy, onclick: move |_| creating.set(false), "Cancelar" }
                            button { r#type: "submit", class: "btn am-btn am-btn-danger-solid", disabled: new_name().trim().is_empty() || is_busy,
                                if busy().as_deref() == Some("new") {
                                    Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" }
                                } else {
                                    "Criar"
                                }
                            }
                        }
                    } else {
                        button { class: "atp-item atp-new", disabled: is_busy, onclick: move |_| creating.set(true),
                            span { class: "atp-item-cover atp-new-icon", Icon { svg: icons::PLUS, size: 18 } }
                            span { class: "atp-item-title", "Nova playlist" }
                        }
                    }
                    if all.len() > 6 {
                        label { class: "atp-filter",
                            Icon { svg: icons::SEARCH, size: 14 }
                            input {
                                r#type: "text",
                                value: "{filter}",
                                oninput: move |e| filter.set(e.value()),
                                placeholder: "Buscar playlist",
                                "aria-label": "Buscar playlist",
                                maxlength: "100",
                            }
                        }
                    }
                    div { class: "atp-list custom-scrollbar",
                        for p in own.into_iter().filter(|p| fq.is_empty() || normalize(&p.name).contains(&fq)) {
                            {
                                let (id, song) = (p.id.clone(), own_track.clone());
                                rsx! {
                                    button { key: "{p.id}", r#type: "button", class: "atp-item", disabled: is_busy,
                                        onclick: move |_| {
                                            playlists.add(&id, &song);
                                            ctx.add_to.set(None);
                                        },
                                        span { class: "atp-item-cover atp-new-icon", Icon { svg: icons::MONITOR, size: 18 } }
                                        span { class: "atp-item-text",
                                            span { class: "atp-item-title", "{p.name}" }
                                            span { class: "atp-track-artist", "Neste computador" }
                                        }
                                    }
                                }
                            }
                        }
                        if q.loading || q.error.is_some() {
                            AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| q.reload.run(), list: true }
                        } else if shown.is_empty() {
                            p { class: "atp-empty",
                                if fq.is_empty() { "Nenhuma playlist encontrada na sua biblioteca." } else { "Nenhuma playlist com esse nome." }
                            }
                        } else {
                            for pl in shown {
                                {
                                    let p2 = pl.clone();
                                    let mut pick = pick.clone();
                                    let spinning = busy().as_deref() == Some(pl.id.as_str());
                                    rsx! {
                                        button { key: "{pl.id}", class: "atp-item", disabled: is_busy, onclick: move |_| pick(p2.clone(), false),
                                            CoverImage { src: pl.cover.clone(), alt: pl.title.clone(), class: "atp-item-cover" }
                                            span { class: "atp-item-title", "{pl.title}" }
                                            if spinning {
                                                Icon { svg: icons::LOADER2, size: 16, class: "animate-spin" }
                                            } else {
                                                Icon { svg: icons::LIST_MUSIC, size: 16 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

const REPLACE_DIALOG: &str = "replace-track-dialog";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplaceResult {
    new_set_video_id: String,
}

#[component]
fn ReplaceTrackModal(track: Track, row: RowCtx) -> Element {
    let mut ctx = use_context::<TrackMenuCtx>();
    let toasts = use_context::<Toasts>();
    let initial = track.title.trim().to_owned();
    let mut text = use_signal(|| initial.clone());
    let mut query = use_signal(|| initial.clone());
    let mut busy = use_signal(|| None::<String>);
    let mut duplicate = use_signal(|| None::<Duplicate<Track>>);
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let qv = query();
    let key = (!qv.is_empty()).then(|| format!("search:{}", qv.to_lowercase()));
    let q = use_ytm::<SearchResult>(key, "ytm_search", json!({ "query": qv }));
    let results: Vec<Track> = q
        .data
        .as_ref()
        .map(|d| {
            d.tracks
                .iter()
                .filter(|t| t.id != track.id)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let is_busy = busy().is_some();
    let pid = row.playlist_id.clone();
    let old = track.clone();
    let mut close = move || ctx.replace.set(None);

    let pick = move |picked: Track, force: bool| {
        if busy.peek().is_some() {
            return;
        }
        busy.set(Some(picked.id.clone()));
        let (pid, old) = (pid.clone(), old.clone());
        spawn(async move {
            let args = json!({
                "playlistId": pid,
                "oldVideoId": old.id,
                "oldSetVideoId": old.set_video_ids.last(),
                "newVideoId": picked.id,
                "force": force,
            });
            match bridge::invoke::<_, ReplaceResult>("ytm_playlist_replace", &args).await {
                Ok(r) => {
                    cache::invalidate(&format!("playlist:{pid}"));
                    let undo = (
                        pid.clone(),
                        picked.id.clone(),
                        r.new_set_video_id,
                        old.id.clone(),
                    );
                    toasts.show_action(
                        format!("\"{}\" trocada por \"{}\"", old.title, picked.title),
                        Kind::Success,
                        "Desfazer",
                        move || {
                            let (pid, new_id, new_set, old_id) = undo.clone();
                            spawn_forever(async move {
                                let args = json!({
                                    "playlistId": pid,
                                    "oldVideoId": new_id,
                                    "oldSetVideoId": new_set,
                                    "newVideoId": old_id,
                                    "force": true,
                                });
                                if let Err(e) = bridge::invoke::<_, ReplaceResult>(
                                    "ytm_playlist_replace",
                                    &args,
                                )
                                .await
                                {
                                    toasts.show(
                                        replace_error(&e, "Não foi possível desfazer a troca"),
                                        Kind::Error,
                                    );
                                }
                                cache::invalidate(&format!("playlist:{pid}"));
                            });
                        },
                    );
                    busy.set(None);
                    ctx.replace.set(None);
                }
                Err(e) => {
                    busy.set(None);
                    if e.duplicate {
                        duplicate.set(Some(dup_from(picked, &e)));
                    } else {
                        cache::invalidate(&format!("playlist:{pid}"));
                        toasts.show(
                            replace_error(&e, "Não foi possível substituir a música"),
                            Kind::Error,
                        );
                    }
                }
            }
        });
    };

    let mut pick_dup = pick.clone();
    rsx! {
        div { class: "modal-backdrop atp-backdrop", onclick: move |_| close(),
            div {
                id: REPLACE_DIALOG,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Substituir música",
                "data-no-media-keys": "true",
                class: "modal-card atp-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(REPLACE_DIALOG, move || ctx.replace.set(None)))),
                div { class: "atp-header",
                    div { class: "atp-header-title",
                        Icon { svg: icons::ARROW_LEFT_RIGHT, size: 18 }
                        h3 { "Substituir música" }
                    }
                    button { class: "icon-btn icon-btn--close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| close(),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "atp-track",
                    CoverImage { src: track.cover.clone(), alt: track.title.clone(), class: "atp-track-cover" }
                    div { class: "atp-track-info",
                        span { class: "atp-track-title", "{track.title}" }
                        span { class: "atp-track-artist", "{track.artist}" }
                    }
                }
                if let Some(dup) = duplicate() {
                    div { class: "atp-confirm", role: "alert",
                        p {
                            if dup.version {
                                "Outra versão de "
                                strong { "“{dup.target.title}”" }
                                "{existing_suffix(&dup.existing_title)} já está nesta playlist. Substituir mesmo assim?"
                            } else {
                                strong { "“{dup.target.title}”" }
                                " já está nesta playlist. Substituir mesmo assim?"
                            }
                        }
                        div { class: "atp-confirm-actions",
                            button { class: "btn btn--secondary am-btn", disabled: is_busy, onclick: move |_| duplicate.set(None), "Cancelar" }
                            button {
                                class: "btn am-btn am-btn-danger-solid",
                                disabled: is_busy,
                                onclick: move |_| pick_dup(dup.target.clone(), true),
                                if is_busy { Icon { svg: icons::LOADER2, size: 14, class: "animate-spin" } }
                                span { "Substituir" }
                            }
                        }
                    }
                } else {
                    form {
                        class: "atp-filter",
                        role: "search",
                        onsubmit: move |e| {
                            e.prevent_default();
                            let t = text.peek().trim().to_owned();
                            if !t.is_empty() {
                                query.set(t);
                            }
                        },
                        Icon { svg: icons::SEARCH, size: 14 }
                        input {
                            "data-autofocus": "true",
                            r#type: "text",
                            value: "{text}",
                            oninput: move |e| text.set(e.value()),
                            placeholder: "Buscar a música certa",
                            "aria-label": "Buscar a música para colocar no lugar",
                            maxlength: "150",
                        }
                    }
                    div { class: "atp-list custom-scrollbar",
                        if q.loading || q.error.is_some() {
                            AsyncState { loading: q.loading, error: q.error.clone(), on_retry: move |_| q.reload.run(), list: true }
                        } else if results.is_empty() {
                            p { class: "atp-empty", "Nenhuma música encontrada." }
                        } else {
                            for t in results {
                                {
                                    let t2 = t.clone();
                                    let mut pick = pick.clone();
                                    let spinning = busy().as_deref() == Some(t.id.as_str());
                                    let dur = if t.duration > 0.0 { format!(" · {}", tracklist::format_duration(t.duration)) } else { String::new() };
                                    rsx! {
                                        button { key: "{t.id}", class: "atp-item", disabled: is_busy, onclick: move |_| pick(t2.clone(), false),
                                            CoverImage { src: t.cover.clone(), alt: t.title.clone(), class: "atp-item-cover" }
                                            span { class: "atp-item-text",
                                                span { class: "atp-item-title", "{t.title}" }
                                                span { class: "atp-track-artist", "{t.artist}{dur}" }
                                            }
                                            if spinning {
                                                Icon { svg: icons::LOADER2, size: 16, class: "animate-spin" }
                                            } else {
                                                Icon { svg: icons::ARROW_LEFT_RIGHT, size: 16 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn replace_error(e: &AppError, fallback: &str) -> String {
    if e.needs_cookie || e.offline || e.message.is_empty() {
        edit_error_text(e, fallback)
    } else {
        e.message.clone()
    }
}

#[component]
fn LocalAddModal(track: Track) -> Element {
    let mut ctx = use_context::<TrackMenuCtx>();
    let playlists = use_context::<Playlists>();
    let mut a11y = use_signal(|| None::<ModalA11y>);
    let mut name = use_signal(String::new);
    let list = playlists.list.read().clone();
    let first = track.clone();
    rsx! {
        div { class: "modal-backdrop atp-backdrop", onclick: move |_| ctx.add_to.set(None),
            div {
                id: ADD_DIALOG,
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Adicionar à playlist",
                "data-no-media-keys": "true",
                class: "modal-card atp-card",
                onclick: move |e| e.stop_propagation(),
                onmounted: move |_| a11y.set(Some(ModalA11y::open(ADD_DIALOG, move || ctx.add_to.set(None)))),
                div { class: "atp-header",
                    div { class: "atp-header-title", h3 { "Adicionar à playlist" } }
                    button { class: "icon-btn icon-btn--close", title: "Fechar", "aria-label": "Fechar", onclick: move |_| ctx.add_to.set(None),
                        Icon { svg: icons::X, size: 18 }
                    }
                }
                div { class: "local-add-list custom-scrollbar",
                    for p in list {
                        {
                            let (id, song) = (p.id.clone(), track.clone());
                            let n = p.tracks.len();
                            rsx! {
                                button {
                                    key: "{p.id}",
                                    r#type: "button",
                                    class: "local-add-item",
                                    onclick: move |_| {
                                        playlists.add(&id, &song);
                                        ctx.add_to.set(None);
                                    },
                                    strong { "{p.name}" }
                                    span { if n == 1 { "1 música" } else { "{n} músicas" } }
                                }
                            }
                        }
                    }
                }
                form {
                    class: "local-add-new",
                    onsubmit: move |e| {
                        e.prevent_default();
                        if playlists.create(&name.peek(), vec![first.clone()]).is_some() {
                            ctx.add_to.set(None);
                        }
                    },
                    input {
                        r#type: "text",
                        "aria-label": "Nome da nova playlist",
                        placeholder: "Nova playlist",
                        maxlength: "80",
                        value: "{name}",
                        oninput: move |e| name.set(e.value()),
                    }
                    button { r#type: "submit", class: "btn btn--primary", disabled: name().trim().is_empty(), "Criar e adicionar" }
                }
            }
        }
    }
}

#[component]
pub fn TrackMenuHost() -> Element {
    let ctx = use_context::<TrackMenuCtx>();
    let menu_open = ctx.menu.read().is_some();
    let menu = use_last(ctx.menu.read().clone());
    let add_open = ctx.add_to.read().is_some();
    let add = use_last(ctx.add_to.read().clone());
    let replace_open = ctx.replace.read().is_some();
    let replace = use_last(ctx.replace.read().clone());
    let connected = *use_context::<Player>().connected.read();
    rsx! {
        Presence { open: menu_open, exit_ms: 100,
            for m in menu {
                TrackMenu { key: "{m.track.id}-{m.x}-{m.y}", state: m }
            }
        }
        Presence { open: add_open,
            for t in add {
                if !connected || is_local_id(&t.id) {
                    LocalAddModal { key: "{t.id}", track: t }
                } else {
                    AddToPlaylistModal { key: "{t.id}", track: t }
                }
            }
        }
        Presence { open: replace_open,
            for (t, row) in replace {
                ReplaceTrackModal { key: "{t.id}", track: t, row }
            }
        }
    }
}
