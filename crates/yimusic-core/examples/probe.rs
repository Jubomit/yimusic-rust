use std::collections::HashSet;

use yimusic_core::innertube::{next, pages, search, Client};
use yimusic_core::vault::read_electron_vault;
use yimusic_types::Track;

fn show(label: &str, tracks: &[Track], n: usize) {
    println!("{label}: {} faixas", tracks.len());
    for t in tracks.iter().take(n) {
        println!(
            "  [{}] {} — {} | {} | {}s | {} | capa:{}{}",
            t.kind,
            t.title,
            t.artist,
            t.album,
            t.duration,
            t.id,
            !t.cover.is_empty(),
            t.copies
                .map(|c| format!(" | cópias:{c}"))
                .unwrap_or_default()
        );
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cookie = std::env::var_os("YIMUSIC_LEGACY_DIR")
        .and_then(|d| read_electron_vault(std::path::Path::new(&d)))
        .and_then(|s| s.cookie().map(str::to_owned));
    println!(
        "sessão: {}",
        if cookie.is_some() {
            "cookie"
        } else {
            "anônima"
        }
    );
    let client = Client::new(cookie, None).expect("cliente");
    let arg = args.get(1).map(String::as_str).unwrap_or("");
    let t0 = std::time::Instant::now();
    match args.first().map(String::as_str) {
        Some("search") => match search::search(&client, if arg.is_empty() { "lofi" } else { arg }).await {
            Ok(r) => {
                show("faixas", &r.tracks, 8);
                println!("playlists {} vídeos {} artistas {} corrigida '{}'", r.playlists.len(), r.videos.len(), r.artists.len(), r.corrected_query);
            }
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some("home") => match pages::home(&client).await {
            Ok(h) => {
                println!("seções: {}", h.sections.len());
                for s in &h.sections {
                    println!("  {} — {} faixas, {} cartões", s.title, s.tracks.len(), s.playlists.len());
                }
                if let Some(s) = h.sections.first() {
                    show("1ª seção", &s.tracks, 3);
                }
            }
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some("library") => match pages::library(&client).await {
            Ok(l) => {
                println!("cartões: {}", l.playlists.len());
                for p in &l.playlists {
                    println!("  [{}] {} — {} ({})", p.kind, p.title, p.subtitle, p.id);
                }
            }
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some(kind @ ("liked" | "playlist")) => {
            let id = if kind == "liked" { "LM" } else { arg };
            match pages::playlist(&client, id, &HashSet::new()).await {
                Ok(p) => {
                    println!("{} | editável:{} completa:{} repetidas:{} | desc: {}", p.name, p.editable, p.complete, p.duplicates, p.description.chars().take(60).collect::<String>());
                    show("faixas", &p.tracks, 4);
                    println!("  com horário de adição: {}", p.tracks.iter().filter(|t| t.added_at.is_some()).count());
                }
                Err(e) => println!("erro: {e} ({})", e.kind()),
            }
        }
        Some("album") => match pages::album(&client, arg).await {
            Ok(p) => {
                println!("{} | {}", p.name, p.description);
                show("faixas", &p.tracks, 4);
            }
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some("artist") => match pages::artist(&client, arg).await {
            Ok(a) => {
                println!("{} | capa:{} | {}", a.name, !a.cover.is_empty(), a.description.chars().take(60).collect::<String>());
                show("músicas", &a.tracks, 4);
                for s in &a.sections {
                    println!("  {} — {} faixas, {} cartões", s.title, s.tracks.len(), s.playlists.len());
                }
            }
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some("related") => match next::related(&client, arg).await {
            Ok(r) => show("relacionadas", &r.tracks, 5),
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        Some("link") => match next::track_from_link(&client, &search::video_id_from_query(arg).unwrap_or_default()).await {
            Some(t) => show("link", &[t], 1),
            None => println!("link não abriu"),
        },
        Some("versions") => println!("versões: {:?}", next::version_ids_of(&client, arg).await),
        Some("lyrics") => match next::youtube_lyrics(&client, arg).await {
            Ok(Some(text)) => println!("letra YT: {} linhas, 1ª: {}", text.lines().count(), text.lines().next().unwrap_or("")),
            Ok(None) => println!("sem letra no YouTube Music"),
            Err(e) => println!("erro: {e} ({})", e.kind()),
        },
        _ => eprintln!("uso: probe <search|home|library|liked|playlist|album|artist|related|link|versions|lyrics> [arg]"),
    }
    println!("({} ms)", t0.elapsed().as_millis());
}
