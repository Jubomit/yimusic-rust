use dioxus::prelude::*;
use yimusic_types::Track;

use crate::state::Player;

pub fn remove_at(queue: &mut Vec<Track>, current: usize, at: usize) -> Option<usize> {
    if queue.len() <= 1 || at >= queue.len() || at == current {
        return None;
    }
    queue.remove(at);
    Some(if at < current { current - 1 } else { current })
}

pub fn restore_at(
    queue: &mut Vec<Track>,
    current: usize,
    track: Track,
    at: usize,
    neighbors: &(String, String),
) -> Option<usize> {
    if track.id.is_empty() || queue.iter().any(|t| t.id == track.id) {
        return None;
    }
    let at = at.min(queue.len());
    let prev = at
        .checked_sub(1)
        .and_then(|i| queue.get(i))
        .map_or("", |t| t.id.as_str());
    let next = queue.get(at).map_or("", |t| t.id.as_str());
    if prev != neighbors.0 || next != neighbors.1 {
        return None;
    }
    queue.insert(at, track);
    Some(if at <= current { current + 1 } else { current })
}

pub fn move_item(queue: &mut Vec<Track>, current: usize, from: usize, to: usize) -> Option<usize> {
    if from == to || from >= queue.len() || to >= queue.len() {
        return None;
    }
    let item = queue.remove(from);
    queue.insert(to, item);
    Some(if from == current {
        to
    } else if from < current && to >= current {
        current - 1
    } else if from > current && to <= current {
        current + 1
    } else {
        current
    })
}

pub fn shuffle_from(
    queue: &[Track],
    current: usize,
    rand: impl FnMut(usize) -> usize,
) -> Vec<Track> {
    if queue.is_empty() {
        return Vec::new();
    }
    let at = current.min(queue.len() - 1);
    let mut out = queue[..=at].to_vec();
    out.extend(crate::tracklist::shuffle_with(&queue[at + 1..], rand));
    out
}

#[derive(Clone)]
pub struct Snapshot {
    queue: Vec<Track>,
    index: usize,
}

impl Player {
    fn set_queue(&mut self, q: Vec<Track>, index: usize) {
        self.queue.set(q);
        self.index.set(index);
        self.check_preload();
        self.save_session();
    }

    pub fn remove_from_queue(&mut self, at: usize) -> Option<(Track, usize, (String, String))> {
        let mut q = self.queue.peek().clone();
        let track = q.get(at)?.clone();
        let id = |i: Option<usize>| {
            i.and_then(|i| q.get(i))
                .map(|t| t.id.clone())
                .unwrap_or_default()
        };
        let neighbors = (id(at.checked_sub(1)), id(Some(at + 1)));
        let cur = *self.index.peek();
        let index = remove_at(&mut q, cur, at)?;
        self.set_queue(q, index);
        Some((track, at, neighbors))
    }

    pub fn restore_queue_item(&mut self, track: Track, at: usize, neighbors: (String, String)) {
        let mut q = self.queue.peek().clone();
        let cur = *self.index.peek();
        if let Some(index) = restore_at(&mut q, cur, track, at, &neighbors) {
            self.set_queue(q, index);
        }
    }

    pub fn move_queue_item(&mut self, from: usize, to: usize) {
        let mut q = self.queue.peek().clone();
        let cur = *self.index.peek();
        if let Some(index) = move_item(&mut q, cur, from, to) {
            self.set_queue(q, index);
        }
    }

    pub fn clear_queue(&mut self) -> Option<Snapshot> {
        let q = self.queue.peek().clone();
        if q.len() <= 1 {
            return None;
        }
        let index = *self.index.peek();
        let keep: Vec<Track> = q.get(index).cloned().into_iter().collect();
        self.set_queue(keep, 0);
        Some(Snapshot { queue: q, index })
    }

    pub fn restore_full_queue(&mut self, s: Snapshot) {
        if s.queue.is_empty() {
            return;
        }
        let cur = self.current.peek().id.clone();
        let index = restore_index(&s.queue, s.index, &cur);
        self.set_queue(s.queue, index);
    }

    pub fn shuffle_queue(&mut self) {
        let q = self.queue.peek().clone();
        if q.len() <= 1 {
            return;
        }
        let index = *self.index.peek();
        let next = shuffle_from(&q, index, |n| {
            (js_sys::Math::random() * n as f64) as usize % n.max(1)
        });
        self.clear_played();
        self.set_queue(next, index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(ids: &[&str]) -> Vec<Track> {
        ids.iter()
            .map(|i| Track {
                id: (*i).into(),
                ..Track::default()
            })
            .collect()
    }
    fn ids(v: &[Track]) -> String {
        v.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join("")
    }

    #[test]
    fn remove_and_restore() {
        let mut v = q(&["a", "b", "c", "d"]);
        assert_eq!(remove_at(&mut v, 2, 2), None, "a atual não sai");
        assert_eq!(remove_at(&mut v, 2, 0), Some(1));
        assert_eq!(ids(&v), "bcd");
        let n = (String::new(), "b".to_owned());
        assert_eq!(
            restore_at(
                &mut v,
                1,
                Track {
                    id: "a".into(),
                    ..Track::default()
                },
                0,
                &n
            ),
            Some(2)
        );
        assert_eq!(ids(&v), "abcd");
        let mut w = q(&["x", "y"]);
        assert_eq!(
            restore_at(
                &mut w,
                0,
                Track {
                    id: "a".into(),
                    ..Track::default()
                },
                0,
                &n
            ),
            None
        );
    }

    #[test]
    fn move_keeps_current() {
        let mut v = q(&["a", "b", "c", "d"]);
        assert_eq!(move_item(&mut v, 1, 3, 0), Some(2));
        assert_eq!(ids(&v), "dabc");
        assert_eq!(move_item(&mut v, 2, 2, 3), Some(3));
        assert_eq!(move_item(&mut v, 0, 0, 9), None);
    }

    #[test]
    fn shuffle_keeps_head() {
        let v = q(&["a", "b", "c", "d", "e"]);
        let mut s = 3usize;
        let out = shuffle_from(&v, 1, |n| {
            s = (s * 17 + 5) % 23;
            s % n
        });
        assert_eq!(ids(&out[..2]), "ab");
        let mut rest: Vec<_> = out[2..].iter().map(|t| t.id.clone()).collect();
        rest.sort();
        assert_eq!(rest.join(""), "cde");
        assert!(shuffle_from(&[], 0, |_| 0).is_empty());
    }
}

/// C-05: desfazer "Limpar fila" volta à posição salva quando ela ainda é a
/// faixa atual (com faixa repetida, a primeira ocorrência do id ficava no
/// lugar errado); só procura pelo id se a atual mudou.
fn restore_index(queue: &[Track], saved: usize, current_id: &str) -> usize {
    let saved = saved.min(queue.len().saturating_sub(1));
    if current_id.is_empty() || queue.get(saved).is_some_and(|t| t.id == current_id) {
        return saved;
    }
    queue
        .iter()
        .position(|t| t.id == current_id)
        .unwrap_or(saved)
}

#[cfg(test)]
mod restore_tests {
    use super::*;

    fn t(id: &str) -> Track {
        Track {
            id: id.into(),
            ..Track::default()
        }
    }

    #[test]
    fn undo_clear_keeps_saved_occurrence() {
        let q = vec![t("aaaaaaaaaaa"), t("bbbbbbbbbbb"), t("aaaaaaaaaaa")];
        assert_eq!(restore_index(&q, 2, "aaaaaaaaaaa"), 2);
        assert_eq!(restore_index(&q, 2, "bbbbbbbbbbb"), 1);
        assert_eq!(restore_index(&q, 9, ""), 2);
    }
}
