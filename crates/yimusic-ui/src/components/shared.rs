use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use wasm_bindgen::JsCast;
use yimusic_types::{AppError, PlaylistCard, Track};

use crate::bridge;
use crate::dom::{self, sleep_ms, Listener};
use crate::icons::{self, Icon};
use crate::state::{is_hex_color, Nav, Player};
use crate::theme::{self, ThemeCtx};
use crate::toast::{Kind, Toasts};
use crate::tracklist::{self, SORT_OPTIONS};
use crate::userdata::UserData;

const MARQUEE_SPEED: f64 = 32.0;
const COVER_RETRY_DELAYS: [i32; 5] = [1500, 4000, 8000, 15000, 30000];

/// C-10: valor seguro para `background-image` em CSS inline. Só capa remota
/// `https://` ou servida pelo protocolo local de mídia; aspas, parênteses,
/// `;`, barra invertida e espaços fechariam o `url()` e injetariam CSS.
pub fn css_image_url(raw: &str) -> String {
    let s = raw.trim();
    let scheme_ok = s.starts_with("https://") || s.starts_with("http://yimusic-media.localhost/");
    let chars_ok = !s.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '(' | ')' | '\\' | ';' | '<' | '>' | '{' | '}'
            )
    });
    if scheme_ok && chars_ok && s.len() <= 2048 {
        format!("url(\"{s}\")")
    } else {
        "none".to_owned()
    }
}

#[component]
pub fn CoverImage(src: String, alt: String, #[props(default)] class: String) -> Element {
    let mut state = use_signal(|| (src.clone(), 0usize, false, false));
    if state.peek().0 != src {
        state.set((src.clone(), 0, false, false));
    }
    let (_, attempt, waiting, failed) = state();

    if src.is_empty() || failed || waiting {
        return rsx! {
            // Capa decorativa (alt vazio): o fallback também some do leitor de tela.
            div {
                class: "cover-fallback {class}",
                role: (!alt.is_empty()).then_some("img"),
                "aria-label": (!alt.is_empty()).then_some(alt.as_str()),
                "aria-hidden": alt.is_empty().then_some("true"),
                Icon { svg: icons::MUSIC, size: 24 }
            }
        };
    }
    let on_error = move |_| {
        let (s, attempt, _, _) = state.peek().clone();
        match COVER_RETRY_DELAYS.get(attempt).copied() {
            None => state.set((s, attempt, false, true)),
            Some(delay) => {
                state.set((s.clone(), attempt, true, false));
                spawn(async move {
                    sleep_ms(delay).await;
                    if state.peek().0 == s {
                        state.set((s, attempt + 1, false, false));
                    }
                });
            }
        }
    };
    rsx! {
        img { key: "{attempt}", src: "{src}", alt: "{alt}", class: "{class}", loading: "lazy", decoding: "async", onerror: on_error }
    }
}

const YT_MUSIC_MARK: &str = r##"<circle cx="12" cy="12" r="11" fill="#fff"/><path fill="#f00" d="M12 0C5.376 0 0 5.376 0 12s5.376 12 12 12 12-5.376 12-12S18.624 0 12 0zm0 19.104c-3.924 0-7.104-3.18-7.104-7.104S8.076 4.896 12 4.896s7.104 3.18 7.104 7.104-3.18 7.104-7.104 7.104zm0-13.332c-3.432 0-6.228 2.796-6.228 6.228S8.568 18.228 12 18.228s6.228-2.796 6.228-6.228S15.432 5.772 12 5.772zM9.684 15.54V8.46L15.816 12l-6.132 3.54z"/>"##;

#[component]
pub fn YtMusicMark(#[props(default = 18)] size: u32) -> Element {
    rsx! {
        svg { class: "ytm-mark", width: "{size}", height: "{size}", view_box: "0 0 24 24", "aria-hidden": "true", dangerous_inner_html: YT_MUSIC_MARK }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Origin {
    YouTube,
    Computer,
}

#[component]
pub fn OriginBadge(origin: Origin) -> Element {
    let label = match origin {
        Origin::YouTube => "YouTube Music",
        Origin::Computer => "Neste computador",
    };
    rsx! {
        span { class: "card-origin-badge", role: "img", "aria-label": "{label}",
            match origin {
                Origin::YouTube => rsx! { YtMusicMark { size: 18 } },
                Origin::Computer => rsx! { Icon { svg: icons::MONITOR, size: 14 } },
            }
        }
    }
}

#[component]
pub fn MosaicCover(tracks: Rc<Vec<Track>>, alt: String) -> Element {
    let mut covers: Vec<&str> = Vec::new();
    for t in tracks.iter() {
        if !t.cover.is_empty() && !covers.contains(&t.cover.as_str()) {
            covers.push(&t.cover);
        }
        if covers.len() == 4 {
            break;
        }
    }
    if covers.len() < 2 {
        return rsx! {};
    }
    let cells: Vec<String> = (0..4)
        .map(|i| covers[i % covers.len()].to_owned())
        .collect();
    rsx! {
        div { class: "mosaic-cover", role: "img", "aria-label": "{alt}",
            for (i, src) in cells.into_iter().enumerate() {
                CoverImage { key: "{src}-{i}", src, alt: "" }
            }
        }
    }
}

#[component]
pub fn Avatar(
    src: String,
    #[props(default)] alt: String,
    #[props(default)] class: String,
    #[props(default = 18)] size: u32,
) -> Element {
    let mut failed = use_signal(String::new);
    if src.is_empty() || failed() == src {
        return rsx! {
            span { class: "avatar-fallback {class}", role: "img", "aria-label": "{alt}",
                Icon { svg: icons::USER, size }
            }
        };
    }
    let failed_src = src.clone();
    rsx! {
        img { src: "{src}", alt: "{alt}", class: "{class}", referrerpolicy: "no-referrer", onerror: move |_| failed.set(failed_src.clone()) }
    }
}

#[component]
pub fn ArtistLink(track: Track, #[props(default)] class: String) -> Element {
    let nav = use_context::<Nav>();
    if !track.artists.iter().any(|a| !a.id.is_empty()) {
        return rsx! { span { class: "{class}", "{track.artist}" } };
    }
    let last = track.artists.len().saturating_sub(1);
    rsx! {
        span { class: "{class}", title: "{track.artist}",
            for (i, a) in track.artists.iter().cloned().enumerate() {
                if a.id.is_empty() {
                    "{a.name}"
                } else {
                    {
                        let key_artist = a.clone();
                        rsx! {
                            span {
                                role: "link",
                                tabindex: "0",
                                class: "artist-link",
                                onclick: move |e| {
                                    dom::stop_native(&e);
                                    e.stop_propagation();
                                    nav.open_artist(&a);
                                },
                                onkeydown: move |e| {
                                    if e.key() != Key::Enter {
                                        return;
                                    }
                                    e.prevent_default();
                                    e.stop_propagation();
                                    nav.open_artist(&key_artist);
                                },
                                oncontextmenu: move |e| e.stop_propagation(),
                                "{a.name}"
                            }
                        }
                    }
                }
                if i < last { ", " }
            }
        }
    }
}

#[component]
pub fn EmptyState(
    icon: &'static str,
    title: String,
    #[props(default)] text: String,
    #[props(default)] action: Option<(String, EventHandler<()>)>,
) -> Element {
    rsx! {
        div { class: "empty-state-box",
            Icon { svg: icon, size: 48, class: "empty-icon" }
            h3 { "{title}" }
            if !text.is_empty() { p { "{text}" } }
            if let Some((label, on_click)) = action {
                button { class: "btn btn--secondary storage-btn", onclick: move |_| on_click.call(()),
                    span { "{label}" }
                }
            }
        }
    }
}

#[component]
fn SkeletonGrid() -> Element {
    rsx! {
        div { class: "sk-grid", "aria-hidden": "true",
            for i in 0..8 {
                div { key: "{i}", class: "sk-card",
                    div { class: "sk-block sk-cover" }
                    div { class: "sk-block sk-line w70" }
                    div { class: "sk-block sk-line w45" }
                }
            }
        }
    }
}

#[component]
fn SkeletonList() -> Element {
    rsx! {
        div { class: "sk-list", "aria-hidden": "true",
            for i in 0..8 {
                div { key: "{i}", class: "sk-row",
                    div { class: "sk-block sk-thumb" }
                    div { class: "sk-meta",
                        div { class: "sk-block sk-line w70" }
                        div { class: "sk-block sk-line w45" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn AsyncState(
    loading: bool,
    error: Option<AppError>,
    #[props(default)] on_retry: Option<EventHandler<()>>,
    #[props(default = "Carregando do YouTube Music...".to_owned())] label: String,
    #[props(default)] list: bool,
) -> Element {
    if loading {
        return rsx! {
            div { role: "status", "aria-label": "{label}",
                if list { SkeletonList {} } else { SkeletonGrid {} }
            }
        };
    }
    let Some(error) = error else { return rsx! {} };
    if error.needs_cookie {
        return rsx! {
            div { class: "empty-state-box",
                Icon { svg: icons::KEY_ROUND, size: 40, class: "empty-icon" }
                h3 { "{error.message}" }
            }
        };
    }
    rsx! {
        div { class: "empty-state-box",
            Icon { svg: icons::WIFI_OFF, size: 40, class: "empty-icon" }
            h3 { "{error.message}" }
            if let Some(retry) = on_retry {
                button { class: "btn btn--secondary storage-btn", onclick: move |_| retry.call(()),
                    Icon { svg: icons::REFRESH_CW, size: 15 }
                    span { "Tentar novamente" }
                }
            }
        }
    }
}

fn flags(player: &Player, data: &UserData, id: &str) -> (bool, bool, bool) {
    let active = player.current.read().id == id;
    (active, active && *player.playing.read(), data.is_liked(id))
}

#[component]
pub fn TrackCard(track: Track, queue: Rc<Vec<Track>>) -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let menu = use_context::<crate::components::trackmenu::TrackMenuCtx>();
    let (active, playing, liked) = flags(&player, &data, &track.id);
    let heart_fill = if liked { "currentColor" } else { "none" };
    let (t1, t3, t4, t5) = (track.clone(), track.clone(), track.clone(), track.clone());
    let label = format!("Reproduzir {} de {}", track.title, track.artist);
    rsx! {
        div {
            class: if active { "quick-pick-item is-active" } else { "quick-pick-item" },
            oncontextmenu: move |e| menu.open_at(&t3, &e, None),
            button {
                r#type: "button",
                class: "qp-hit",
                "aria-label": "{label}",
                onclick: move |_| player.play_track(&t1, &queue),
            }
            div { class: "qp-thumb-wrap",
                CoverImage { src: track.cover.clone(), alt: track.title.clone() }
                div { class: if playing { "qp-play-badge playing" } else { "qp-play-badge" },
                    Icon { svg: icons::PLAY, size: 16, fill: "currentColor" }
                }
            }
            div { class: "qp-details",
                span { class: "qp-title", "{track.title}" }
                ArtistLink { track: track.clone(), class: "qp-artist" }
            }
            button {
                class: if liked { "icon-btn qp-fav-btn liked" } else { "icon-btn qp-fav-btn" },
                title: if liked { "Remover dos favoritos" } else { "Favoritar" },
                "aria-label": if liked { "Remover {track.title} dos favoritos" } else { "Favoritar {track.title}" },
                "aria-pressed": "{liked}",
                onclick: move |e| {
                    e.stop_propagation();
                    data.toggle_like(&t4);
                },
                Icon { svg: icons::HEART, size: 16, fill: heart_fill }
            }
            button {
                class: "icon-btn track-more-btn",
                title: "Mais ações",
                "aria-label": "Mais ações: {track.title}",
                "aria-haspopup": "menu",
                onclick: move |e| {
                    e.stop_propagation();
                    menu.open_at(&t5, &e, None);
                },
                Icon { svg: icons::ELLIPSIS, size: 16 }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct RowCtx {
    pub playlist_id: String,
}

/// Faixas repetidas na mesma playlist precisam de chave única: o id do vídeo
/// sozinho faz o diff keyed trocar/hover no item errado.
fn track_row_key(track: &Track, index: usize) -> String {
    format!("{}-{index}", track.id)
}

fn highlight_index(tracks: &[Track], set_video_id: Option<&str>) -> Option<usize> {
    let set_video_id = set_video_id?;
    tracks
        .iter()
        .position(|t| t.set_video_ids.iter().any(|set| set == set_video_id))
}

/// Marquee do título: o botão primário cobre a linha, então o hover é lido no
/// contêiner e repassado ao título.
fn toggle_title_marquee(e: &Event<MouseData>, on: bool) {
    use dioxus::web::WebEventExt;
    let Some(target) = e
        .as_web_event()
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    let Ok(Some(row)) = target.closest(".top-track-row") else {
        return;
    };
    let Ok(Some(title)) = row.query_selector(".track-row-title") else {
        return;
    };
    let Ok(title) = title.dyn_into::<web_sys::HtmlElement>() else {
        return;
    };
    if !on {
        let _ = title.class_list().remove_1("marquee");
        return;
    }
    let over = title.scroll_width() - title.client_width();
    if over > 4 {
        let secs = (f64::from(over) / MARQUEE_SPEED).max(1.5);
        let _ = title
            .style()
            .set_property("--marquee-time", &format!("{secs:.2}s"));
        let _ = title
            .style()
            .set_property("--marquee-shift", &format!("-{}px", over + 12));
        let _ = title.class_list().add_1("marquee");
    }
}

#[component]
pub fn TrackRow(
    track: Track,
    queue: Rc<Vec<Track>>,
    index: usize,
    total: usize,
    #[props(default)] row_ctx: Option<RowCtx>,
    #[props(default)] highlighted: bool,
) -> Element {
    let mut player = use_context::<Player>();
    let data = use_context::<UserData>();
    let menu = use_context::<crate::components::trackmenu::TrackMenuCtx>();
    let (active, playing, liked) = flags(&player, &data, &track.id);
    let copies = track.copies.filter(|c| *c > 1);
    let downloaded = use_context::<crate::downloads::Downloads>().is_downloaded(&track.id);
    let heart_fill = if liked { "currentColor" } else { "none" };
    let (t1, t3, t4, t5) = (track.clone(), track.clone(), track.clone(), track.clone());
    let (c1, c2) = (row_ctx.clone(), row_ctx);
    let label = format!("Reproduzir {} de {}", track.title, track.artist);
    let row_class = match (active, highlighted) {
        (true, true) => "top-track-row is-active is-highlighted",
        (true, false) => "top-track-row is-active",
        (false, true) => "top-track-row is-highlighted",
        (false, false) => "top-track-row",
    };
    rsx! {
        div { id: highlighted.then(|| format!("track-row-{index}")), role: "listitem", "aria-setsize": "{total}", "aria-posinset": "{index + 1}",
            div {
                class: "{row_class}",
                onmouseenter: move |e| toggle_title_marquee(&e, true),
                onmouseleave: move |e| toggle_title_marquee(&e, false),
                oncontextmenu: move |e| menu.open_at(&t3, &e, c1.clone()),
                button {
                    r#type: "button",
                    class: "track-row-hit",
                    "aria-label": "{label}",
                    onclick: move |_| player.play_track(&t1, &queue),
                }
                span { class: "rank-num",
                    if playing {
                        div { class: "mini-bars-playing", span {} span {} span {} }
                    } else {
                        "{index + 1}"
                    }
                }
                // Telas-10: o botão da linha já diz "Reproduzir <título>"; a capa é decorativa.
                CoverImage { src: track.cover.clone(), alt: "", class: "track-row-thumb" }
                div { class: "track-row-meta",
                    span {
                        class: "track-row-title",
                        span { class: "track-row-title-text", "{track.title}" }
                        if downloaded {
                            span { class: "track-downloaded-badge", title: "Disponível offline", "aria-label": "Disponível offline",
                                Icon { svg: icons::ARROW_DOWN_TO_LINE, size: 13, stroke_width: 2.4 }
                            }
                        }
                        if let Some(n) = copies {
                            span { class: "track-copies-badge", title: "Está {n} vezes nesta playlist", "{n}×" }
                        }
                    }
                    ArtistLink { track: track.clone(), class: "track-row-artist" }
                }
                span { class: "track-row-album", "{track.album}" }
                span { class: "track-row-plays", "{tracklist::format_duration(track.duration)}" }
                span { class: "track-row-actions",
                    button {
                        class: if liked { "icon-btn track-row-like-btn liked" } else { "icon-btn track-row-like-btn" },
                        title: if liked { "Remover das curtidas" } else { "Curtir" },
                        "aria-label": if liked { "Remover {track.title} das curtidas" } else { "Curtir {track.title}" },
                        "aria-pressed": "{liked}",
                        onclick: move |e| {
                            e.stop_propagation();
                            data.toggle_like(&t4);
                        },
                        Icon { svg: icons::HEART, size: 19, fill: heart_fill }
                    }
                    button {
                        class: "icon-btn track-more-btn",
                        title: "Mais ações",
                        "aria-label": "Mais ações: {track.title}",
                        "aria-haspopup": "menu",
                        onclick: move |e| {
                            e.stop_propagation();
                            menu.open_at(&t5, &e, c2.clone());
                        },
                        Icon { svg: icons::ELLIPSIS, size: 19 }
                    }
                }
            }
        }
    }
}

#[component]
fn SortMenu(sort: String, natural: &'static str, on_sort: EventHandler<String>) -> Element {
    let mut open = use_signal(|| false);
    let listeners = use_hook(|| Rc::new(RefCell::new(Vec::<Listener>::new())));
    let l2 = listeners.clone();
    use_effect(move || {
        let is_open = open();
        let mut ls = l2.borrow_mut();
        ls.clear();
        if !is_open {
            return;
        }
        ls.extend(Listener::document("mousedown", false, move |e| {
            if !dom::event_inside(&e, ".tracks-sort") {
                open.set(false);
            }
        }));
        ls.extend(Listener::document("keydown", true, move |e| {
            if e.dyn_ref::<web_sys::KeyboardEvent>()
                .is_some_and(|k| k.key() == "Escape")
            {
                e.stop_propagation();
                open.set(false);
            }
        }));
    });
    use_drop(move || listeners.borrow_mut().clear());
    let label = tracklist::sort_label(&sort, natural);
    let is_open = open();
    rsx! {
        div { class: "tracks-sort",
            button {
                r#type: "button",
                class: if is_open { "btn btn--secondary tracks-sort-btn open" } else { "btn btn--secondary tracks-sort-btn" },
                "aria-haspopup": "listbox",
                "aria-expanded": "{is_open}",
                "aria-label": "Ordenar músicas: {label}",
                onclick: move |_| open.set(!is_open),
                span { "{label}" }
            }
            if is_open {
                ul { class: "tracks-sort-menu", role: "listbox", "aria-label": "Ordenar músicas",
                    for (key, _) in SORT_OPTIONS {
                        li { key: "{key}", role: "option", "aria-selected": "{key == sort}",
                            button {
                                r#type: "button",
                                class: if key == sort { "active" } else { "" },
                                onclick: move |_| {
                                    on_sort.call(key.to_owned());
                                    open.set(false);
                                },
                                span { {tracklist::sort_label(key, natural)} }
                                if key == sort {
                                    Icon { svg: icons::CHECK, size: 14 }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SearchField(
    query: String,
    on_query: EventHandler<String>,
    placeholder: &'static str,
) -> Element {
    let mut local = use_signal(|| query.clone());
    let mut generation = use_signal(|| 0u32);
    let mut applied = use_signal(|| query.clone());
    use_effect(use_reactive!(|query| {
        if *applied.peek() != query {
            applied.set(query.clone());
            local.set(query);
            generation += 1;
        }
    }));
    let mut apply = move |value: String, immediate: bool| {
        local.set(value.clone());
        generation += 1;
        if immediate {
            applied.set(value.clone());
            on_query.call(value);
            return;
        }
        let mine = *generation.peek();
        spawn(async move {
            sleep_ms(200).await;
            if *generation.peek() == mine {
                applied.set(value.clone());
                on_query.call(value);
            }
        });
    };
    rsx! {
            div { class: "tracks-search",
                Icon { svg: icons::SEARCH, size: 18 }
                input {
                    r#type: "text",
                    value: "{local}",
                    oninput: move |e| apply(e.value(), false),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape && !local.peek().is_empty() {
                            e.stop_propagation();
                            apply(String::new(), true);
                        }
                    },
                    placeholder,
                    "aria-label": placeholder,
                    maxlength: "100",
                }
                if !query.is_empty() {
                    button { r#type: "button", class: "tracks-search-clear", "aria-label": "Limpar busca", onclick: move |_| apply(String::new(), true),
                        Icon { svg: icons::X, size: 14 }
                    }
                }
            }
    }
}

#[component]
pub fn TrackToolbar(
    query: String,
    on_query: EventHandler<String>,
    sort: String,
    on_sort: EventHandler<String>,
    shown: usize,
    total: usize,
    #[props(default = "Buscar nesta lista")] placeholder: &'static str,
    #[props(default = "Ordem da lista")] natural: &'static str,
    #[props(default = true)] search: bool,
) -> Element {
    rsx! {
        div { class: "tracks-toolbar",
            if search {
                SearchField { query: query.clone(), on_query, placeholder }
            }
            SortMenu { sort, natural, on_sort }
            if !query.trim().is_empty() {
                span { class: "tracks-count", "{shown} de {total} músicas" }
            }
        }
    }
}

#[component]
pub fn DownloadAllButton(
    tracks: Rc<Vec<Track>>,
    label: String,
    done_word: &'static str,
) -> Element {
    let dl = use_context::<crate::downloads::Downloads>();
    if !yimusic_types::containment::YOUTUBE_DOWNLOADS_ENABLED {
        return rsx! {};
    }
    let all = !tracks.is_empty() && tracks.iter().all(|t| dl.is_downloaded(&t.id));
    let some_queued = tracks.iter().any(|t| dl.is_queued(&t.id));
    let list = tracks.clone();
    rsx! {
        button {
            r#type: "button",
            class: if all { "btn btn--secondary btn--lg hero-shuffle-btn is-downloaded" } else { "btn btn--secondary btn--lg hero-shuffle-btn" },
            title: if all { "Todas as músicas desta lista já estão baixadas" } else { "Baixar músicas para ouvir offline" },
            onclick: move |_| dl.download_many(list.to_vec(), label.clone()),
            if all {
                Icon { svg: icons::CHECK, size: 18 }
            } else if some_queued {
                Icon { svg: icons::LOADER2, size: 18, class: "animate-spin" }
            } else {
                Icon { svg: icons::DOWNLOAD_CLOUD, size: 18 }
            }
            span { if all { "{done_word}" } else if some_queued { "Baixando…" } else { "Baixar" } }
        }
    }
}

pub fn play_all(mut player: Player, _data: UserData, tracks: &[Track], shuffled: bool) {
    let list = if shuffled {
        tracklist::shuffle(tracks)
    } else {
        tracks.to_vec()
    };
    if let Some(first) = list.first() {
        player.play_track(first, &list);
    }
}

#[component]
pub fn TrackListSection(tracks: Rc<Vec<Track>>) -> Element {
    let player = use_context::<Player>();
    let data = use_context::<UserData>();
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| "default".to_owned());
    let src = tracks.clone();
    let visible = use_memo(use_reactive!(|src| {
        Rc::new(tracklist::sort_tracks(
            tracklist::filter_tracks(&src, &query()),
            &sort(),
        ))
    }));
    if tracks.is_empty() {
        return rsx! {};
    }
    let visible = visible();
    let (v1, v2) = (visible.clone(), visible.clone());
    let q = query();
    rsx! {
        div { class: "detail-actions-row", style: "margin-bottom: 12px;",
            if !visible.is_empty() {
                button { class: "btn btn--primary btn--lg hero-play-btn", onclick: move |_| play_all(player, data, &v1, false),
                    Icon { svg: icons::PLAY, size: 18, fill: "currentColor" }
                    span { "Reproduzir Tudo" }
                }
                button { class: "btn btn--secondary btn--lg hero-shuffle-btn", onclick: move |_| play_all(player, data, &v2, true),
                    Icon { svg: icons::SHUFFLE, size: 18 }
                    span { "Aleatório" }
                }
            }
        }
        TrackToolbar {
            query: q.clone(),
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
                text: "Nada em “{q.trim()}”. Tente outro título, artista ou álbum.",
            }
        } else {
            div { class: "top-tracks-table",
                VirtualTrackList { tracks: visible.clone(), queue: visible.clone() }
            }
        }
    }
}

const VIRTUALIZE_THRESHOLD: usize = 60;
const ROW_STRIDE: f64 = 62.0;
const OVERSCAN: usize = 10;

#[component]
pub fn VirtualTrackList(
    tracks: Rc<Vec<Track>>,
    queue: Rc<Vec<Track>>,
    #[props(default)] row_ctx: Option<RowCtx>,
) -> Element {
    let nav = use_context::<Nav>();
    let total = tracks.len();
    let virtualize = total > VIRTUALIZE_THRESHOLD;
    let highlight = nav.playlist_highlight.read().clone();
    let highlighted_index = highlight_index(&tracks, highlight.as_deref());
    let mut range = use_signal(|| (0usize, total.min(32)));
    let mut scroll_generation = use_signal(|| 0u64);
    let mut wrap = use_signal(|| None::<web_sys::Element>);
    let listeners = use_hook(|| Rc::new(RefCell::new(Vec::<Listener>::new())));
    let mut count = use_signal(|| total);
    if *count.peek() != total {
        count.set(total);
    }

    let l2 = listeners.clone();
    use_effect(move || {
        let n = count();
        let el = wrap();
        let mut ls = l2.borrow_mut();
        ls.clear();
        let (Some(el), Some(scroller)) = (el, dom::element_by_id("main-scroll-area")) else {
            return;
        };
        let mut measure = {
            let scroller = scroller.clone();
            move || {
                let wrap_top = el.get_bounding_client_rect().top();
                let scroller_top = scroller.get_bounding_client_rect().top();
                let past = (scroller_top - wrap_top).max(0.0);
                let view = match scroller.client_height() {
                    0 => 800.0,
                    h => f64::from(h),
                };
                let start = ((past / ROW_STRIDE).floor() as usize).saturating_sub(OVERSCAN);
                let end = (((past + view) / ROW_STRIDE).ceil() as usize + OVERSCAN).min(n);
                if *range.peek() != (start, end) {
                    range.set((start, end));
                }
            }
        };
        measure();
        let mut m2 = measure.clone();
        ls.push(Listener::on(scroller.into(), "scroll", false, move |_| {
            measure()
        }));
        ls.extend(Listener::window("resize", false, move |_| m2()));
    });
    let effect_tracks = tracks.clone();
    use_effect(move || {
        let generation = {
            let mut current = scroll_generation.write();
            *current = current.saturating_add(1);
            *current
        };
        let _ = count();
        let highlight = nav.playlist_highlight.read().clone();
        let Some(index) = highlight_index(&effect_tracks, highlight.as_deref()) else {
            return;
        };
        let Some(scroller) = dom::element_by_id("main-scroll-area") else {
            return;
        };
        let start = index.saturating_sub(OVERSCAN);
        let end = (index + OVERSCAN + 1).min(total);
        let offset = wrap()
            .map(|el| {
                el.get_bounding_client_rect().top() - scroller.get_bounding_client_rect().top()
                    + f64::from(scroller.scroll_top())
            })
            .unwrap_or(0.0);
        let view = match scroller.client_height() {
            0 => 800.0,
            h => f64::from(h),
        };
        let target = (offset + index as f64 * ROW_STRIDE - view / 2.0).max(0.0) as i32;
        range.set((start, end));
        scroller.set_scroll_top(target);
        let mut target_range = range;
        spawn(async move {
            sleep_ms(80).await;
            if *scroll_generation.peek() != generation {
                return;
            }
            target_range.set((start, end));
            if let Some(scroller) = dom::element_by_id("main-scroll-area") {
                scroller.set_scroll_top(target);
            }
            sleep_ms(30).await;
            if *scroll_generation.peek() != generation {
                return;
            }
            if let Some(row) = dom::element_by_id(&format!("track-row-{index}")) {
                dom::scroll_into_view_smooth(&row);
            }
        });
    });
    use_drop(move || listeners.borrow_mut().clear());

    let label = format!("{total} {}", if total == 1 { "faixa" } else { "faixas" });
    if !virtualize {
        return rsx! {
            div { class: "tracks-list", role: "list", "aria-label": "{label}",
                for (i, t) in tracks.iter().enumerate() {
                    {
                        let key = track_row_key(t, i);
                        rsx! {
                            TrackRow {
                                key: "{key}",
                                track: t.clone(),
                                queue: queue.clone(),
                                index: i,
                                total,
                                row_ctx: row_ctx.clone(),
                                highlighted: highlighted_index == Some(i)
                            }
                        }
                    }
                }
            }
        };
    }
    let (r0, r1) = range();
    let start = r0.min(total.saturating_sub(1));
    let end = (start + 1).max(r1.min(total));
    let top = start as f64 * ROW_STRIDE;
    let bottom = (total - end) as f64 * ROW_STRIDE;
    rsx! {
        div {
            class: "virtual-tracks-slice",
            role: "list",
            "aria-label": "{label}",
            style: "padding-top: {top}px; padding-bottom: {bottom}px;",
            onmounted: move |e| {
                use dioxus::web::WebEventExt;
                wrap.set(Some(e.as_web_event()));
            },
            for (i, t) in tracks[start..end].iter().enumerate() {
                {
                    let at = start + i;
                    let key = track_row_key(t, at);
                    rsx! {
                        TrackRow {
                            key: "{key}",
                            track: t.clone(),
                            queue: queue.clone(),
                            index: at,
                            total,
                            row_ctx: row_ctx.clone(),
                            highlighted: highlighted_index == Some(at)
                        }
                    }
                }
            }
        }
    }
}

pub fn playlist_url(pl: &PlaylistCard) -> String {
    if pl.kind == "album" && !pl.browse_id.is_empty() {
        let encoded: String = js_sys::encode_uri_component(&pl.browse_id).into();
        return format!("https://music.youtube.com/browse/{encoded}");
    }
    let encoded: String = js_sys::encode_uri_component(&pl.id).into();
    format!("https://music.youtube.com/playlist?list={encoded}")
}

pub fn open_external(url: String) {
    spawn(async move {
        let _ =
            bridge::invoke::<_, ()>("app_open_external", &serde_json::json!({ "url": url })).await;
    });
}

pub const EDGE: f64 = 8.0;

pub fn menu_size(el: &web_sys::Element) -> (f64, f64) {
    use wasm_bindgen::JsCast;
    let r = el.get_bounding_client_rect();
    el.dyn_ref::<web_sys::HtmlElement>()
        .map_or((r.width(), r.height()), |e| {
            (f64::from(e.offset_width()), f64::from(e.offset_height()))
        })
}

pub fn fit_menu(x: f64, y: f64, flip_y: f64, w: f64, h: f64) -> (f64, f64) {
    let (vw, vh) = web_sys::window()
        .map(|win| {
            (
                win.inner_width()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1280.0),
                win.inner_height()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(800.0),
            )
        })
        .unwrap_or((1280.0, 800.0));
    let left = x.min(vw - w - EDGE).max(EDGE);
    let top = if y + h > vh - EDGE {
        (flip_y - h).max(EDGE)
    } else {
        y
    };
    (left, top)
}

pub fn use_menu_close(selector: &'static str, on_close: impl FnMut() + Clone + 'static) {
    let listeners = use_hook(|| {
        let mut ls = Vec::new();
        let mut c1 = on_close.clone();
        ls.extend(Listener::window("pointerdown", true, move |e| {
            if !dom::event_inside(&e, selector) {
                c1();
            }
        }));
        for name in ["resize", "blur"] {
            let mut c = on_close.clone();
            ls.extend(Listener::window(name, false, move |_| c()));
        }
        let mut c = on_close.clone();
        ls.extend(Listener::window("scroll", true, move |_| c()));
        Rc::new(RefCell::new(ls))
    });
    use_drop(move || listeners.borrow_mut().clear());
}

#[component]
fn PlaylistMenu(playlist: PlaylistCard, x: f64, y: f64, on_close: EventHandler<()>) -> Element {
    let toasts = use_context::<Toasts>();
    let data = use_context::<UserData>();
    let mut pos = use_signal(|| (x, y));
    use_menu_close(".track-menu", move || on_close.call(()));
    let saved = playlist.kind != "album" && data.is_saved(&playlist.id);
    let is_album = playlist.kind == "album";
    let (p1, p2, p3, p4, p5) = (
        playlist.clone(),
        playlist.clone(),
        playlist.clone(),
        playlist.clone(),
        playlist.clone(),
    );
    let (left, top) = pos();
    rsx! {
        div {
            class: "track-menu",
            role: "menu",
            "aria-label": "Ações de {playlist.title}",
            "data-no-media-keys": "true",
            style: "left: {left}px; top: {top}px;",
            oncontextmenu: move |e| e.prevent_default(),
            onmounted: move |e| {
                use dioxus::web::WebEventExt;
                let el: web_sys::Element = e.as_web_event();
                let (w, h) = menu_size(&el);
                pos.set(fit_menu(x, y, y, w, h));
            },
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    on_close.call(());
                    let url = playlist_url(&p1);
                    spawn(async move {
                        let ok = dom::copy_text(&url).await;
                        toasts.show(
                            if ok { "Link copiado" } else { "Não foi possível copiar o link" },
                            if ok { Kind::Success } else { Kind::Error },
                        );
                    });
                },
                Icon { svg: icons::LINK2, size: 16 }
                span { "Copiar link" }
            }
            button { r#type: "button", role: "menuitem",
                onclick: move |_| {
                    on_close.call(());
                    open_external(playlist_url(&p2));
                },
                Icon { svg: icons::EXTERNAL_LINK, size: 16 }
                span { "Abrir no YouTube Music" }
            }
            if !is_album {
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        on_close.call(());
                        crate::playlist_io::export_playlist(p3.clone(), false, toasts);
                    },
                    Icon { svg: icons::DOWNLOAD, size: 16 }
                    span { "Exportar .m3u8" }
                }
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        on_close.call(());
                        crate::playlist_io::export_playlist(p4.clone(), true, toasts);
                    },
                    Icon { svg: icons::DOWNLOAD, size: 16 }
                    span { "Exportar .json" }
                }
                button { r#type: "button", role: "menuitem",
                    onclick: move |_| {
                        on_close.call(());
                        data.toggle_saved(&p5);
                    },
                    Icon { svg: if saved { icons::BOOKMARK_CHECK } else { icons::BOOKMARK }, size: 16 }
                    span { if saved { "Remover das playlists salvas" } else { "Salvar na biblioteca" } }
                }
            }
        }
    }
}

#[component]
pub fn PlaylistCardView(
    playlist: PlaylistCard,
    #[props(default)] show_private: bool,
    #[props(default)] community: bool,
    #[props(default)] removable: bool,
    #[props(default = true)] savable: bool,
    #[props(default)] origin: bool,
    #[props(default)] tracks: Option<Rc<Vec<Track>>>,
) -> Element {
    let nav = use_context::<Nav>();
    let data = use_context::<UserData>();
    let toasts = use_context::<Toasts>();
    let mut menu = use_signal(|| None::<(f64, f64)>);
    let is_album = playlist.kind == "album";
    let is_private = !is_album && data.is_private(&playlist.id);
    if is_private && !show_private {
        return rsx! {};
    }
    let can_save = savable && !community && !is_album;
    let saved = can_save && data.is_saved(&playlist.id);
    let mosaic = playlist.cover.is_empty() && tracks.as_ref().is_some_and(|t| t.len() > 1);
    let (p1, p3, p4) = (playlist.clone(), playlist.clone(), playlist.id.clone());
    let open_label = if is_album {
        format!("Abrir álbum {}", playlist.title)
    } else {
        format!("Abrir playlist {}", playlist.title)
    };
    let remove_title = playlist.title.clone();
    rsx! {
        div {
            class: "playlist-card glass-panel",
            oncontextmenu: move |e| {
                e.prevent_default();
                let c = e.client_coordinates();
                menu.set(Some((c.x, c.y)));
            },
            button {
                r#type: "button",
                class: "card-hit",
                "aria-label": "{open_label}",
                onclick: move |_| nav.open_playlist(p1.clone()),
            }
            div { class: "card-thumb-wrap",
                if let (true, Some(t)) = (mosaic, tracks.clone()) {
                    MosaicCover { tracks: t, alt: playlist.title.clone() }
                } else {
                    CoverImage { src: playlist.cover.clone(), alt: playlist.title.clone() }
                }
                if is_private {
                    span { class: "card-private-badge", title: "Playlist privada", Icon { svg: icons::LOCK, size: 14 } }
                }
                if can_save {
                    button {
                        r#type: "button",
                        class: if saved { "icon-btn card-save-btn saved" } else { "icon-btn card-save-btn" },
                        "aria-label": if saved { "Remover {playlist.title} das playlists salvas" } else { "Salvar {playlist.title} na biblioteca" },
                        "aria-pressed": "{saved}",
                        title: if saved { "Remover da biblioteca" } else { "Salvar na biblioteca" },
                        onclick: move |e| {
                            e.stop_propagation();
                            data.toggle_saved(&p3);
                        },
                        Icon { svg: if saved { icons::BOOKMARK_CHECK } else { icons::BOOKMARK }, size: 14 }
                    }
                }
                if origin {
                    OriginBadge { origin: Origin::YouTube }
                }
                if community {
                    span { class: "card-community-badge", "Salva no app" }
                }
                if removable {
                    button {
                        r#type: "button",
                        class: "icon-btn card-remove-btn",
                        "aria-label": "Remover {playlist.title} das salvas da comunidade",
                        title: "Remover da biblioteca",
                        onclick: move |e| {
                            e.stop_propagation();
                            if let Some((at, entry)) = data.take_saved(&p4) {
                                toasts.show_action(
                                    format!("“{remove_title}” removida das playlists salvas"),
                                    Kind::Info,
                                    "Desfazer",
                                    move || {
                                        let userdata = data;
                                        userdata.restore_saved(at, entry.clone());
                                        toasts.show("Playlist restaurada", Kind::Success);
                                    },
                                );
                            }
                        },
                        Icon { svg: icons::X, size: 14 }
                    }
                }
            }
            div { class: "card-info",
                h3 { class: "card-title", "{playlist.title}" }
                p { class: "card-subtitle", "{playlist.subtitle}" }
            }
        }
        if let Some((x, y)) = menu() {
            PlaylistMenu { playlist: playlist.clone(), x, y, on_close: move |_| menu.set(None) }
        }
    }
}

const THEME_OPTIONS: [(&str, &str, &str); 5] = [
    ("light", "Tema claro", icons::SUN),
    ("dark", "Tema escuro", icons::MOON),
    ("auto", "Tema do sistema", icons::MONITOR),
    ("oled", "Tema OLED (preto puro)", icons::CIRCLE),
    ("sunset", "Tema sunset", icons::SUNSET),
];

#[component]
pub fn ThemeToggle(#[props(default)] class: String) -> Element {
    let ctx = use_context::<ThemeCtx>();
    let current = ctx.theme.read().clone();
    rsx! {
        div { class: "theme-toggle {class}", role: "radiogroup", "aria-label": "Tema",
            for (id, label, svg) in THEME_OPTIONS {
                button {
                    key: "{id}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": "{current == id}",
                    "aria-label": "{label}",
                    title: "{label}",
                    class: if current == id { "icon-btn theme-toggle-btn active" } else { "icon-btn theme-toggle-btn" },
                    onclick: move |_| theme::set_theme(ctx, id),
                    Icon { svg, size: 15 }
                }
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct CoverColor {
    color: String,
}

pub fn use_hero_accent(cover: String, color: String) -> String {
    let mut accent = use_signal(|| {
        if is_hex_color(&color) {
            color.clone()
        } else {
            String::new()
        }
    });
    let mut asked = use_signal(String::new);
    use_effect(use_reactive!(|(cover, color)| {
        asked.set(cover.clone());
        if is_hex_color(&color) {
            accent.set(color.clone());
            return;
        }
        if cover.is_empty() {
            return;
        }
        spawn(async move {
            let res = bridge::invoke::<_, CoverColor>(
                "ytm_cover_color",
                &serde_json::json!({ "url": cover }),
            )
            .await;
            if let Ok(c) = res {
                if *asked.peek() == cover && !c.color.is_empty() {
                    accent.set(c.color);
                }
            }
        });
    }));
    accent()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_image_url_blocks_css_injection() {
        assert_eq!(
            css_image_url("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj"),
            "url(\"https://lh3.googleusercontent.com/abc=w544-h544-l90-rj\")"
        );
        assert_eq!(
            css_image_url("http://yimusic-media.localhost/cover/BSTsnWoslP4"),
            "url(\"http://yimusic-media.localhost/cover/BSTsnWoslP4\")"
        );
        for bad in [
            "",
            "http://example.com/a.jpg",
            "javascript:alert(1)",
            "https://x.com/a.jpg); background: red",
            "https://x.com/a\".jpg",
            "https://x.com/a'.jpg",
            "https://x.com/a\\29.jpg",
            "https://x.com/a b.jpg",
            "https://x.com/a\n.jpg",
        ] {
            assert_eq!(css_image_url(bad), "none", "{bad:?}");
        }
    }

    #[test]
    fn highlight_uses_set_video_id() {
        let tracks = vec![
            Track {
                id: "abc".into(),
                set_video_ids: vec!["SET1".into()],
                ..Track::default()
            },
            Track {
                id: "abc".into(),
                set_video_ids: vec!["SET2".into()],
                ..Track::default()
            },
        ];
        assert_eq!(highlight_index(&tracks, Some("SET2")), Some(1));
        assert_eq!(highlight_index(&tracks, Some("MISSING")), None);
        assert_eq!(highlight_index(&tracks, None), None);
    }

    #[test]
    fn repeated_tracks_get_distinct_row_keys() {
        let track = Track {
            id: "abc".into(),
            ..Track::empty()
        };
        assert_eq!(track_row_key(&track, 0), "abc-0");
        assert_eq!(track_row_key(&track, 1), "abc-1");
        assert_ne!(
            track_row_key(&track, 0),
            track_row_key(&track, 1),
            "mesma faixa repetida não pode compartilhar a chave"
        );
    }
}
