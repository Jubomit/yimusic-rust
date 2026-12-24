use std::cmp::Ordering;

use yimusic_types::Track;

pub const SORT_OPTIONS: [(&str, &str); 9] = [
    ("default", "Ordem da lista"),
    ("added-desc", "Adicionadas (recentes)"),
    ("title-asc", "Título (A–Z)"),
    ("title-desc", "Título (Z–A)"),
    ("artist-asc", "Artista (A–Z)"),
    ("artist-groups", "Artista (agrupado)"),
    ("album-asc", "Álbum (A–Z)"),
    ("duration-asc", "Duração (menor)"),
    ("duration-desc", "Duração (maior)"),
];

pub fn sort_label(key: &str, natural: &'static str) -> &'static str {
    if key == SORT_OPTIONS[0].0 {
        return natural;
    }
    SORT_OPTIONS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(SORT_OPTIONS[0].1, |(_, l)| l)
}

pub fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        })
        .collect()
}

pub fn filter_tracks(tracks: &[Track], query: &str) -> Vec<Track> {
    let q = normalize(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return tracks.to_vec();
    }
    tracks
        .iter()
        .filter(|t| {
            let hay = normalize(&format!("{} {} {}", t.title, t.artist, t.album));
            words.iter().all(|w| hay.contains(w))
        })
        .cloned()
        .collect()
}

pub fn collate(a: &str, b: &str) -> Ordering {
    let (a, b) = (normalize(a), normalize(b));
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let ord = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

fn first_artist(t: &Track) -> &str {
    t.artists
        .first()
        .map_or(t.artist.as_str(), |a| a.name.as_str())
}

pub fn sort_tracks(tracks: Vec<Track>, key: &str) -> Vec<Track> {
    let mut out = tracks;
    let added = |t: &Track| t.added_at.filter(|v| v.is_finite()).unwrap_or(0.0);
    match key {
        "title-asc" => out.sort_by(|a, b| collate(&a.title, &b.title)),
        "title-desc" => out.sort_by(|a, b| collate(&b.title, &a.title)),
        "artist-asc" => out.sort_by(|a, b| collate(&a.artist, &b.artist)),
        "album-asc" => out.sort_by(|a, b| collate(&a.album, &b.album)),
        "duration-asc" => out.sort_by(|a, b| a.duration.total_cmp(&b.duration)),
        "duration-desc" => out.sort_by(|a, b| b.duration.total_cmp(&a.duration)),
        "added-desc" => out.sort_by(|a, b| added(b).total_cmp(&added(a))),
        "artist-groups" => out.sort_by(|a, b| collate(first_artist(a), first_artist(b))),
        _ => {}
    }
    out
}

pub fn shuffle_with<T: Clone>(list: &[T], mut rand: impl FnMut(usize) -> usize) -> Vec<T> {
    let mut out = list.to_vec();
    for i in (1..out.len()).rev() {
        out.swap(i, rand(i + 1));
    }
    out
}

pub fn shuffle<T: Clone>(list: &[T]) -> Vec<T> {
    shuffle_with(list, |n| (js_sys::Math::random() * n as f64) as usize % n)
}

pub fn format_duration(secs: f64) -> String {
    if secs > 0.0 {
        crate::state::format_time(secs)
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str, album: &str, duration: f64) -> Track {
        Track {
            id: title.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration,
            ..Track::default()
        }
    }

    #[test]
    fn filter_needs_every_word_ignoring_accents() {
        let list = vec![
            t("Hello", "Adele", "25", 1.0),
            t("Açaí", "Djavan", "Luz", 1.0),
        ];
        assert_eq!(filter_tracks(&list, "adele hello").len(), 1);
        assert_eq!(filter_tracks(&list, "ACAI")[0].title, "Açaí");
        assert_eq!(filter_tracks(&list, "  ").len(), 2);
        assert!(filter_tracks(&list, "adele luz").is_empty());
    }

    #[test]
    fn collate_ignores_case_accents_and_orders_numbers() {
        assert_eq!(collate("Faixa 2", "faixa 10"), Ordering::Less);
        assert_eq!(collate("Ábaco", "abaco"), Ordering::Equal);
        assert_eq!(collate("b", "Á"), Ordering::Greater);
    }

    #[test]
    fn sorts_are_stable_and_added_falls_back_to_original() {
        let list = vec![
            t("b", "X", "", 3.0),
            t("a", "X", "", 1.0),
            t("c", "W", "", 2.0),
        ];
        let ids = |v: Vec<Track>| v.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(sort_tracks(list.clone(), "title-asc")), ["a", "b", "c"]);
        assert_eq!(
            ids(sort_tracks(list.clone(), "duration-desc")),
            ["b", "c", "a"]
        );
        assert_eq!(
            ids(sort_tracks(list.clone(), "artist-groups")),
            ["c", "b", "a"]
        );
        assert_eq!(
            ids(sort_tracks(list.clone(), "added-desc")),
            ["b", "a", "c"]
        );
        assert_eq!(ids(sort_tracks(list, "default")), ["b", "a", "c"]);
    }

    #[test]
    fn shuffle_keeps_every_item() {
        let mut seed = 7usize;
        let out = shuffle_with(&[1, 2, 3, 4, 5], |n| {
            seed = (seed * 31 + 11) % 97;
            seed % n
        });
        let mut sorted = out.clone();
        sorted.sort();
        assert_eq!(sorted, [1, 2, 3, 4, 5]);
    }
}
