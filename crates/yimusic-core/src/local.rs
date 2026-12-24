use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use yimusic_types::{is_local_id, LyricsData, Track, LOCAL_PREFIX};

use yimusic_audio::decode::{self, EXTENSIONS};

use crate::lyrics::parse_lrc;
use crate::util::write_atomic;

const INDEX: &str = "library.json";
const BROKEN: &str = "library.corrompida.json";
const COVERS: &str = "covers";
const COVER_ROUTE: &str = "http://yimusic-media.localhost/local-cover/";
const MAX_TRACKS: usize = 20_000;
const MAX_DEPTH: usize = 12;
const MAX_LYRICS: u64 = 512 * 1024;
const MAX_TEXT: usize = 300;
const FOLDER_COVERS: [&str; 6] = [
    "cover.jpg",
    "folder.jpg",
    "front.jpg",
    "cover.png",
    "folder.png",
    "front.png",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration: f64,
    pub cover: bool,
    pub color: String,
    pub secondary: String,
    pub gain: Option<f64>,
    pub loudness: Option<f64>,
    pub modified: u64,
    pub size: u64,
    pub added_at: f64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    version: u32,
    folders: Vec<PathBuf>,
    tracks: Vec<Entry>,
    hidden: Vec<Hidden>,
}

fn load(bytes: &[u8]) -> serde_json::Result<(Index, usize)> {
    let mut raw: serde_json::Value = serde_json::from_slice(bytes)?;
    let mut skipped = 0;
    if let Some(tracks) = raw.get_mut("tracks").and_then(|t| t.as_array_mut()) {
        let total = tracks.len();
        tracks.retain(|t| Entry::deserialize(t).is_ok());
        skipped = total - tracks.len();
    }
    Ok((serde_json::from_value(raw)?, skipped))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Hidden {
    path: PathBuf,
    modified: u64,
    size: u64,
}

impl Hidden {
    fn covers(&self, path: &Path) -> bool {
        path_key(&self.path) == path_key(path)
            || self.path.file_name() == path.file_name()
                && std::fs::metadata(path).is_ok_and(|m| stamp(&m) == (self.modified, self.size))
                && missing(&self.path)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub moved: usize,
    pub failed: usize,
}

pub struct Library {
    dir: PathBuf,
    index: Mutex<Index>,
    blocked: bool,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn plain(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        const CLOUD_ONLY: u32 = 0x40_0000 | 0x4_0000;
        let attributes = meta.file_attributes();
        !meta.file_type().is_symlink()
            && (attributes & REPARSE_POINT == 0 || attributes & CLOUD_ONLY == 0 && !meta.is_dir())
    }
    #[cfg(not(windows))]
    {
        !meta.file_type().is_symlink()
    }
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn id_for(path: &Path, taken: &HashSet<String>) -> String {
    let mut key = path_key(path);
    loop {
        let hash = Sha256::digest(key.as_bytes());
        let hex: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
        let id = format!("{LOCAL_PREFIX}{hex}");
        if !taken.contains(&id) {
            return id;
        }
        key.push('|');
    }
}

fn missing(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

fn left_library(path: &Path, folders: &[PathBuf]) -> bool {
    let root = folders
        .iter()
        .find(|f| path.starts_with(f))
        .map(PathBuf::as_path)
        .or_else(|| path.parent());
    missing(path) && root.is_some_and(|r| r.is_dir() || r.parent().is_some_and(Path::is_dir))
}

fn find_moved(
    path: &Path,
    size_and_date: (u64, u64),
    lost: &[Entry],
    arrivals: &HashMap<(u64, u64), usize>,
) -> Option<usize> {
    let same = |t: &Entry| (t.modified, t.size) == size_and_date;
    let mut named =
        (0..lost.len()).filter(|&i| same(&lost[i]) && lost[i].path.file_name() == path.file_name());
    if let Some(first) = named.next() {
        return named.next().is_none().then_some(first);
    }
    let mut any = (0..lost.len()).filter(|&i| same(&lost[i]));
    let only = any.next()?;
    (any.next().is_none() && arrivals.get(&size_and_date) == Some(&1)).then_some(only)
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, failed: &mut usize) {
    if depth > MAX_DEPTH || out.len() >= MAX_TRACKS {
        return;
    }
    let list = match std::fs::read_dir(dir) {
        Ok(list) => list,
        Err(e) => {
            tracing::warn!("pasta de músicas não lida: {}", e.kind());
            *failed += 1;
            return;
        }
    };
    let mut entries = Vec::new();
    for entry in list {
        match entry {
            Ok(e) => entries.push(e.path()),
            Err(_) => *failed += 1,
        }
    }
    entries.sort();
    for path in entries {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            *failed += 1;
            continue;
        };
        if !plain(&meta) {
            continue;
        }
        if meta.is_dir() {
            walk(&path, depth + 1, out, failed);
        } else if meta.is_file() && supported(&path) {
            out.push(path);
        }
        if out.len() >= MAX_TRACKS {
            return;
        }
    }
}

fn stamp(meta: &std::fs::Metadata) -> (u64, u64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (modified, meta.len())
}

fn split_name(stem: &str) -> (String, String) {
    let stem = stem.trim();
    let numbered = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    let stem = if numbered.len() < stem.len() && numbered.starts_with([' ', '.', '-', '_']) {
        numbered.trim_start_matches([' ', '.', '-', '_'])
    } else {
        stem
    };
    match stem.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (clean(title), clean(artist))
        }
        _ => (clean(stem), String::new()),
    }
}

struct Read {
    entry: Entry,
    picture: Option<Vec<u8>>,
}

fn read_file(path: &Path, id: &str) -> Result<Read, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let (modified, size) = stamp(&meta);
    let mut entry = Entry {
        id: id.to_owned(),
        path: path.to_owned(),
        modified,
        size,
        added_at: now_ms(),
        ..Entry::default()
    };
    let tags = decode::tags(path)?;
    entry.title = clean(&tags.title);
    entry.artist = clean(&tags.artist);
    entry.album = clean(&tags.album);
    entry.genre = clean(&tags.genre);
    entry.gain = tags.gain;
    entry.duration = Some(tags.duration)
        .filter(|d| d.is_finite())
        .unwrap_or_default();
    let mut picture = tags.picture;
    if entry.title.is_empty() {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (title, artist) = split_name(&stem);
        entry.title = title;
        if entry.artist.is_empty() {
            entry.artist = artist;
        }
    }
    if entry.title.is_empty() {
        entry.title = "Sem título".into();
    }
    if entry.artist.is_empty() {
        entry.artist = "Artista desconhecido".into();
    }
    if picture.is_none() {
        picture = path.parent().and_then(|dir| {
            FOLDER_COVERS
                .iter()
                .find_map(|name| std::fs::read(dir.join(name)).ok())
        });
    }
    Ok(Read { entry, picture })
}

fn plain_lyrics(text: &str) -> Option<LyricsData> {
    let synced = parse_lrc(text);
    if !synced.is_empty() {
        return Some(LyricsData {
            synced: true,
            lines: synced,
        });
    }
    let lines: Vec<_> = text
        .lines()
        .map(|l| yimusic_types::LyricLine {
            time: 0.0,
            text: clean(l),
        })
        .collect();
    lines
        .iter()
        .any(|l| !l.text.is_empty())
        .then_some(LyricsData {
            synced: false,
            lines,
        })
}

impl Library {
    pub fn open(dir: PathBuf) -> Self {
        let path = dir.join(INDEX);
        let (index, blocked) = match std::fs::read(&path) {
            Ok(bytes) => match load(&bytes) {
                Ok((index, 0)) => (index, false),
                Ok((index, skipped)) => {
                    tracing::warn!("biblioteca local: {skipped} faixa(s) ilegível(is) ignorada(s)");
                    let kept = std::fs::copy(&path, dir.join(BROKEN));
                    (index, kept.is_err())
                }
                Err(e) => {
                    tracing::warn!("biblioteca local ilegível: {e}");
                    let kept = std::fs::rename(&path, dir.join(BROKEN));
                    (Index::default(), kept.is_err())
                }
            },
            Err(e) => (Index::default(), e.kind() != std::io::ErrorKind::NotFound),
        };
        Self {
            dir,
            index: Mutex::new(index),
            blocked,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, index: &mut Index) -> Result<(), String> {
        if self.blocked {
            return Err("A biblioteca local não pôde ser lida; nada foi gravado.".into());
        }
        index.version = 1;
        let body = serde_json::to_vec(index).map_err(|e| e.to_string())?;
        write_atomic(&self.dir.join(INDEX), &body)
            .map_err(|_| "Não foi possível gravar a biblioteca local.".to_owned())
    }

    fn cover_path(&self, id: &str) -> PathBuf {
        self.dir.join(COVERS).join(format!("{id}.jpg"))
    }

    pub fn cover(&self, id: &str) -> Option<Vec<u8>> {
        is_local_id(id)
            .then(|| std::fs::read(self.cover_path(id)).ok())
            .flatten()
    }

    pub fn get(&self, id: &str) -> Option<Entry> {
        self.lock().tracks.iter().find(|t| t.id == id).cloned()
    }

    pub fn tracks(&self) -> Vec<Track> {
        self.lock().tracks.iter().map(to_track).collect()
    }

    pub fn set_loudness(&self, id: &str, loudness: f64) {
        let mut index = self.lock();
        if let Some(t) = index.tracks.iter_mut().find(|t| t.id == id) {
            t.loudness = Some(loudness);
            if let Err(e) = self.save(&mut index) {
                tracing::warn!("{e}");
            }
        }
    }

    pub fn lyrics(&self, id: &str) -> Option<LyricsData> {
        let entry = self.get(id)?;
        let side = entry.path.with_extension("lrc");
        let small = std::fs::metadata(&side).is_ok_and(|m| m.len() <= MAX_LYRICS);
        if small {
            if let Ok(bytes) = std::fs::read(&side) {
                if let Some(found) = plain_lyrics(&String::from_utf8_lossy(&bytes)) {
                    return Some(found);
                }
            }
        }
        plain_lyrics(&decode::tags(&entry.path).ok()?.lyrics)
    }

    fn import(
        &self,
        tracks: &[Entry],
        files: Vec<PathBuf>,
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Report {
        let known: HashMap<String, &Entry> =
            tracks.iter().map(|t| (path_key(&t.path), t)).collect();
        let mut taken: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let known_ids: HashSet<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
        let mut seen = HashSet::new();
        let mut todo = Vec::new();
        let mut arrived = Vec::new();
        let mut arrivals: HashMap<(u64, u64), usize> = HashMap::new();
        for path in files {
            let Ok(path) = std::fs::canonicalize(&path) else {
                continue;
            };
            if !seen.insert(path_key(&path)) {
                continue;
            }
            let found = std::fs::metadata(&path).map(|m| stamp(&m)).ok();
            match known.get(&path_key(&path)) {
                Some(t) if found == Some((t.modified, t.size)) => {}
                Some(t) => todo.push((t.id.clone(), path)),
                None => {
                    let found = found.unwrap_or_default();
                    *arrivals.entry(found).or_default() += 1;
                    arrived.push((path, found));
                }
            }
        }
        let mut lost: Vec<Entry> = if arrived.is_empty() {
            Vec::new()
        } else {
            tracks
                .iter()
                .filter(|t| missing(&t.path))
                .cloned()
                .collect()
        };
        let mut moved = HashMap::new();
        for (path, found) in arrived {
            if let Some(at) = find_moved(&path, found, &lost, &arrivals) {
                let old = lost.swap_remove(at);
                if old.path.file_name() != path.file_name() {
                    todo.push((old.id.clone(), path.clone()));
                }
                moved.insert(old.id, path);
            } else {
                let id = id_for(&path, &taken);
                taken.insert(id.clone());
                todo.push((id, path));
            }
        }
        let total = todo.len();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = Mutex::new(Vec::with_capacity(total));
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((id, path)) = todo.get(i) else { break };
                    let read = std::panic::catch_unwind(|| read_file(path, id))
                        .unwrap_or_else(|_| Err("arquivo inválido".into()));
                    let entry = read.map(|mut r| {
                        if let Some(bytes) = r.picture {
                            if let Ok((jpeg, (c1, c2))) = crate::cover::local_cover_jpeg(&bytes) {
                                r.entry.cover = write_atomic(&self.cover_path(id), &jpeg).is_ok();
                                r.entry.color = c1;
                                r.entry.secondary = c2;
                            }
                        }
                        r.entry
                    });
                    let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
                    done.push((i, entry));
                    on_progress(done.len(), total);
                });
            }
        });
        let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
        done.sort_by_key(|(i, _)| *i);
        let mut report = Report::default();
        let mut index = self.lock();
        for t in &mut index.tracks {
            if let Some(path) = moved.remove(&t.id) {
                t.path = path;
                report.moved += 1;
            }
        }
        for (_, entry) in done {
            match entry {
                Ok(mut e) => {
                    let at = index.tracks.iter().position(|t| t.id == e.id);
                    if let Some(at) = at {
                        e.added_at = index.tracks[at].added_at;
                        let renamed = (e.modified, e.size)
                            == (index.tracks[at].modified, index.tracks[at].size);
                        if renamed {
                            e.loudness = index.tracks[at].loudness;
                        } else {
                            report.updated += 1;
                        }
                        index.tracks[at] = e;
                    } else if known_ids.contains(e.id.as_str()) {
                        let _ = std::fs::remove_file(self.cover_path(&e.id));
                    } else if index.tracks.len() < MAX_TRACKS {
                        index.tracks.push(e);
                        report.added += 1;
                    } else {
                        report.failed += 1;
                    }
                }
                Err(e) => {
                    tracing::warn!("faixa local recusada: {e}");
                    report.failed += 1;
                }
            }
        }
        report
    }

    pub fn add(
        &self,
        paths: &[PathBuf],
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Result<Report, String> {
        let tracks = self.lock().tracks.clone();
        let mut failed = 0;
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for path in paths {
            let Ok(meta) = std::fs::symlink_metadata(path) else {
                failed += 1;
                continue;
            };
            if meta.is_dir() && plain(&meta) {
                walk(path, 0, &mut files, &mut failed);
                folders.extend(std::fs::canonicalize(path));
            } else if meta.is_file() && plain(&meta) && supported(path) {
                files.push(path.clone());
            }
        }
        let chosen: HashSet<String> = files
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .map(|p| path_key(&p))
            .collect();
        let mut report = self.import(&tracks, files, on_progress);
        report.failed += failed;
        let mut index = self.lock();
        index
            .hidden
            .retain(|h| !chosen.contains(&path_key(&h.path)));
        for f in folders {
            if !index.folders.contains(&f) {
                index.folders.push(f);
            }
        }
        self.save(&mut index)?;
        Ok(report)
    }

    pub fn refresh(&self, on_progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Report, String> {
        let (tracks, folders, hidden) = {
            let index = self.lock();
            (
                index.tracks.clone(),
                index.folders.clone(),
                index.hidden.clone(),
            )
        };
        let mut failed = 0;
        let mut files = Vec::new();
        for f in folders.iter().filter(|f| f.is_dir()) {
            walk(f, 0, &mut files, &mut failed);
        }
        files.retain(|p| !hidden.iter().any(|h| h.covers(p)));
        files.extend(
            tracks
                .iter()
                .filter(|t| !folders.iter().any(|f| t.path.starts_with(f)))
                .map(|t| t.path.clone()),
        );
        let mut report = self.import(&tracks, files, on_progress);
        report.failed += failed;
        let mut index = self.lock();
        let gone: HashSet<String> = index
            .tracks
            .iter()
            .filter(|t| left_library(&t.path, &folders))
            .map(|t| t.id.clone())
            .collect();
        report.removed = gone.len();
        index.tracks.retain(|t| !gone.contains(&t.id));
        for id in &gone {
            let _ = std::fs::remove_file(self.cover_path(id));
        }
        self.save(&mut index)?;
        Ok(report)
    }

    pub fn wipe(&self) -> bool {
        let mut index = self.lock();
        *index = Index::default();
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => {
                tracing::warn!("biblioteca local não apagada: {e}");
                false
            }
        }
    }

    pub fn remove(&self, ids: &[String]) -> Result<usize, String> {
        let mut index = self.lock();
        let (out, kept): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut index.tracks)
            .into_iter()
            .partition(|t| ids.contains(&t.id));
        index.tracks = kept;
        let removed = out.len();
        if index.tracks.is_empty() {
            index.folders.clear();
            index.hidden.clear();
        } else {
            for t in out {
                if index.folders.iter().any(|f| t.path.starts_with(f)) {
                    index.hidden.push(Hidden {
                        path: t.path,
                        modified: t.modified,
                        size: t.size,
                    });
                }
            }
        }
        self.save(&mut index)?;
        for id in ids.iter().filter(|id| is_local_id(id)) {
            let _ = std::fs::remove_file(self.cover_path(id));
        }
        Ok(removed)
    }
}

pub fn to_track(e: &Entry) -> Track {
    Track {
        id: e.id.clone(),
        title: e.title.clone(),
        artist: e.artist.clone(),
        album: e.album.clone(),
        genre: e.genre.clone(),
        duration: e.duration,
        cover: if e.cover {
            format!("{COVER_ROUTE}{}?v={}", e.id, e.modified)
        } else {
            String::new()
        },
        color: e.color.clone(),
        secondary_color: e.secondary.clone(),
        added_at: Some(e.added_at),
        ..Track::default()
    }
}

pub type SharedLibrary = Arc<Library>;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../yimusic-audio/tests/fixtures")
            .join(name)
    }

    fn setup() -> (tempfile::TempDir, PathBuf, Library) {
        let tmp = tempfile::tempdir().unwrap();
        let music = tmp.path().join("musicas");
        std::fs::create_dir_all(music.join("disco")).unwrap();
        std::fs::copy(fixture("tone.mp3"), music.join("01 - Banda - Canção.mp3")).unwrap();
        std::fs::copy(fixture("tone.webm"), music.join("disco/Outra.webm")).unwrap();
        std::fs::write(music.join("ruim.flac"), b"nada").unwrap();
        std::fs::write(music.join("texto.txt"), b"nada").unwrap();
        let lib = Library::open(tmp.path().join("local"));
        (tmp, music, lib)
    }

    #[test]
    fn imports_a_folder_and_survives_reopening() {
        let (tmp, music, lib) = setup();
        let report = lib.add(std::slice::from_ref(&music), &|_, _| {}).unwrap();
        assert_eq!((report.added, report.failed), (2, 1));
        let tracks = Library::open(tmp.path().join("local")).tracks();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "Canção");
        assert_eq!(tracks[0].artist, "Banda");
        assert!(tracks.iter().all(|t| (t.duration - 3.0).abs() < 0.05));
        assert!(tracks.iter().all(|t| is_local_id(&t.id)));
        let json = serde_json::to_string(&tracks).unwrap();
        assert!(!json.contains("musicas"));
        let again = lib.add(&[music], &|_, _| {}).unwrap();
        assert_eq!(again.added + again.updated, 0);
    }

    #[test]
    fn refresh_follows_the_folder() {
        let (_tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &|_, _| {}).unwrap();
        std::fs::remove_file(music.join("disco/Outra.webm")).unwrap();
        std::fs::copy(fixture("tone.ogg"), music.join("Nova.ogg")).unwrap();
        let report = lib.refresh(&|_, _| {}).unwrap();
        assert_eq!((report.added, report.removed), (1, 1));
        let id = lib.tracks()[0].id.clone();
        assert_eq!(lib.remove(&[id]).unwrap(), 1);
        assert!(music.join("01 - Banda - Canção.mp3").exists());
    }

    fn quiet(_: usize, _: usize) {}

    fn ids(lib: &Library) -> Vec<String> {
        let mut ids: Vec<_> = lib.tracks().into_iter().map(|t| t.id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn a_renamed_folder_keeps_the_same_tracks() {
        let (_tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        let before = ids(&lib);
        std::fs::rename(music.join("disco"), music.join("disco novo")).unwrap();
        let report = lib.refresh(&quiet).unwrap();
        assert_eq!((report.moved, report.added, report.removed), (1, 0, 0));
        assert_eq!(ids(&lib), before);
        assert!(before.iter().all(|id| lib.get(id).unwrap().path.is_file()));
        let again = lib.refresh(&quiet).unwrap();
        assert_eq!((again.moved, again.added, again.removed), (0, 0, 0));
    }

    #[test]
    fn a_renamed_file_keeps_its_id_and_reads_the_new_name() {
        let (_tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        let before = ids(&lib);
        std::fs::rename(
            music.join("disco/Outra.webm"),
            music.join("disco/Renomeada.webm"),
        )
        .unwrap();
        let report = lib.refresh(&quiet).unwrap();
        assert_eq!((report.moved, report.added, report.updated), (1, 0, 0));
        assert_eq!(ids(&lib), before);
        assert!(lib.tracks().iter().any(|t| t.title == "Renomeada"));
    }

    #[test]
    fn a_new_file_in_the_old_place_gets_its_own_id() {
        let (_tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        std::fs::rename(music.join("disco"), music.join("outro")).unwrap();
        lib.refresh(&quiet).unwrap();
        std::fs::create_dir(music.join("disco")).unwrap();
        std::fs::copy(fixture("tone.ogg"), music.join("disco/Outra.webm")).unwrap();
        assert_eq!(lib.refresh(&quiet).unwrap().added, 1);
        let mut unique = ids(&lib);
        unique.dedup();
        assert_eq!(unique.len(), 3);
        assert!(unique.iter().all(|id| is_local_id(id)));
    }

    #[test]
    fn a_deleted_folder_leaves_but_an_unplugged_one_stays() {
        let (tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        std::fs::remove_dir_all(music.join("disco")).unwrap();
        assert_eq!(lib.refresh(&quiet).unwrap().removed, 1);
        assert_eq!(lib.tracks().len(), 1);

        let drive = tmp.path().join("disco externo");
        std::fs::create_dir_all(drive.join("musicas")).unwrap();
        std::fs::copy(fixture("tone.ogg"), drive.join("musicas/Fora.ogg")).unwrap();
        lib.add(&[drive.join("musicas")], &quiet).unwrap();
        std::fs::rename(&drive, tmp.path().join("desligado")).unwrap();
        assert_eq!(lib.refresh(&quiet).unwrap().removed, 0);
        assert_eq!(lib.tracks().len(), 2);
    }

    #[test]
    fn removed_tracks_stay_out_until_chosen_again() {
        let (tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        let id = lib
            .tracks()
            .into_iter()
            .find(|t| t.title == "Outra")
            .unwrap()
            .id;
        lib.remove(&[id]).unwrap();
        let lib = Library::open(tmp.path().join("local"));
        assert_eq!(lib.refresh(&quiet).unwrap().added, 0);
        std::fs::rename(music.join("disco"), music.join("outro")).unwrap();
        assert_eq!(lib.refresh(&quiet).unwrap().added, 0);
        assert_eq!(lib.tracks().len(), 1);
        assert_eq!(lib.add(&[music], &quiet).unwrap().added, 1);
        assert_eq!(lib.refresh(&quiet).unwrap().removed, 0);
        assert_eq!(lib.tracks().len(), 2);
    }

    #[test]
    fn removing_during_a_refresh_sticks() {
        let (_tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        let track = lib.tracks().into_iter().find(|t| t.title == "Outra");
        let id = track.unwrap().id;
        std::fs::copy(fixture("tone.ogg"), music.join("disco/Outra.webm")).unwrap();
        lib.refresh(&|done, total| {
            if done == total {
                assert_eq!(lib.remove(std::slice::from_ref(&id)).unwrap(), 1);
            }
        })
        .unwrap();
        assert!(lib.get(&id).is_none());
        lib.refresh(&quiet).unwrap();
        assert!(lib.get(&id).is_none());
    }

    #[test]
    fn refresh_rereads_single_files_but_not_their_neighbours() {
        let (_tmp, music, lib) = setup();
        let file = music.join("disco/Outra.webm");
        lib.add(std::slice::from_ref(&file), &quiet).unwrap();
        std::fs::copy(fixture("tone.ogg"), music.join("disco/Vizinha.ogg")).unwrap();
        assert_eq!(lib.refresh(&quiet).unwrap(), Report::default());
        std::fs::copy(fixture("tone.ogg"), &file).unwrap();
        let report = lib.refresh(&quiet).unwrap();
        assert_eq!((report.updated, report.added), (1, 0));
    }

    #[test]
    fn unreadable_folders_are_counted() {
        let (_tmp, music, lib) = setup();
        let (mut files, mut failed) = (Vec::new(), 0);
        walk(&music.join("texto.txt"), 0, &mut files, &mut failed);
        assert_eq!((files.len(), failed), (0, 1));
        let report = lib.add(&[music.join("sumiu")], &quiet).unwrap();
        assert_eq!(report.failed, 1);
    }

    #[test]
    fn wipe_forgets_the_index_but_not_the_music() {
        let (tmp, music, lib) = setup();
        lib.add(std::slice::from_ref(&music), &quiet).unwrap();
        assert!(lib.wipe());
        assert!(lib.tracks().is_empty() && !tmp.path().join("local").exists());
        assert!(music.join("disco/Outra.webm").exists());
        assert_eq!(lib.add(&[music], &quiet).unwrap().added, 2);
    }

    #[test]
    fn sidecar_lyrics_are_read() {
        let (_tmp, music, lib) = setup();
        std::fs::write(
            music.join("01 - Banda - Canção.lrc"),
            "[00:01.00]Oi\n[00:02.00]Tchau",
        )
        .unwrap();
        lib.add(&[music], &|_, _| {}).unwrap();
        let found = lib.lyrics(&lib.tracks()[0].id).unwrap();
        assert!(found.synced);
        assert_eq!(found.lines[1].text, "Tchau");
    }

    #[test]
    fn unreadable_index_is_kept_aside() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(INDEX), b"{").unwrap();
        let lib = Library::open(tmp.path().to_owned());
        assert!(lib.tracks().is_empty());
        assert!(tmp.path().join("library.corrompida.json").exists());
    }

    fn wav(rate: u32) -> Vec<u8> {
        let mut out = b"RIFF".to_vec();
        out.extend((36u32 + 16_000).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(rate.to_le_bytes());
        out.extend(16_000u32.to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"data");
        out.extend(16_000u32.to_le_bytes());
        out.resize(44 + 16_000, 0);
        out
    }

    #[test]
    fn a_zero_rate_wav_is_refused_and_the_library_survives() {
        let (tmp, music, lib) = setup();
        std::fs::write(music.join("boa.wav"), wav(8000)).unwrap();
        std::fs::write(music.join("zero.wav"), wav(0)).unwrap();
        let report = lib.add(&[music], &quiet).unwrap();
        assert_eq!((report.added, report.failed), (3, 2));
        assert_eq!(Library::open(tmp.path().join("local")).tracks().len(), 3);
    }

    #[test]
    fn one_unreadable_track_does_not_drop_the_others() {
        let (tmp, music, lib) = setup();
        lib.add(&[music], &quiet).unwrap();
        let dir = tmp.path().join("local");
        let mut raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(INDEX)).unwrap()).unwrap();
        raw["tracks"][0]["duration"] = serde_json::Value::Null;
        std::fs::write(dir.join(INDEX), raw.to_string()).unwrap();
        let lib = Library::open(dir.clone());
        assert_eq!(lib.tracks().len(), 1);
        assert!(dir.join(BROKEN).exists());
        assert_eq!(lib.refresh(&quiet).unwrap().added, 1);
        assert_eq!(Library::open(dir).tracks().len(), 2);
    }

    #[test]
    fn names_without_tags() {
        assert_eq!(split_name("03. Título"), ("Título".into(), String::new()));
        assert_eq!(split_name("1999"), ("1999".into(), String::new()));
        assert_eq!(split_name("A - B"), ("B".into(), "A".into()));
    }
}
