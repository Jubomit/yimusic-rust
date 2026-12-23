use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use yimusic_types::{ArtistRef, LyricsData};

use crate::cover::is_cover_url;
use crate::innertube::parse::{is_channel_id, is_video_id};
use crate::service::clean_text;
use crate::util::write_atomic;

pub const DL_CHUNK_BYTES: u64 = 1024 * 1024;
/// Buffer de escrita/streaming do áudio (PFN-06).
pub const DOWNLOAD_BUFFER_BYTES: usize = 8 * 1024 * 1024;
pub const MEDIA_CHUNK_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_AUDIO_BYTES: u64 = 250 * 1024 * 1024;
pub const DEFAULT_QUOTA_GB: u64 = 10;
pub const GB_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ENQUEUE: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub album: String,
    pub duration: u64,
    pub cover: String,
    pub color: String,
    pub secondary_color: String,
}

fn hex_color(v: &Value) -> String {
    v.as_str()
        .filter(|s| {
            s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub fn sanitize_track(raw: &Value) -> Option<DownloadTrack> {
    let id = raw.get("id")?.as_str().filter(|id| is_video_id(id))?;
    let text = |k: &str, max| clean_text(raw.get(k).and_then(Value::as_str).unwrap_or(""), max);
    let title = Some(text("title", 200))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Sem título".into());
    let artist = Some(text("artist", 200))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Artista desconhecido".into());
    let duration = raw
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && *d > 0.0)
        .map_or(0, |d| (d.round() as u64).min(24 * 3600));
    let cover = raw
        .get("cover")
        .and_then(Value::as_str)
        .filter(|c| is_cover_url(c))
        .unwrap_or("")
        .to_owned();
    let artists = raw
        .get("artists")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .take(10)
                .filter_map(|a| {
                    let name = clean_text(a.get("name")?.as_str()?, 120);
                    let id = a
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|i| is_channel_id(i))
                        .unwrap_or("");
                    (!name.is_empty()).then(|| ArtistRef {
                        name,
                        id: id.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(DownloadTrack {
        id: id.to_owned(),
        title,
        artist,
        artists,
        album: text("album", 200),
        duration,
        cover,
        color: hex_color(raw.get("color").unwrap_or(&Value::Null)),
        secondary_color: hex_color(raw.get("secondaryColor").unwrap_or(&Value::Null)),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub album: String,
    pub duration: u64,
    pub precise_duration: f64,
    pub lkfs: Option<f64>,
    pub mime_type: String,
    pub ext: String,
    pub bytes: u64,
    pub has_cover: bool,
    pub has_lyrics: bool,
    pub color: String,
    pub secondary_color: String,
    pub remote_cover: String,
    pub downloaded_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct IndexFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    tracks: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub album: String,
    pub duration: u64,
    pub cover: String,
    pub color: String,
    pub secondary_color: String,
    pub bytes: u64,
    pub has_lyrics: bool,
    pub downloaded_at: u64,
    pub offline_ready: bool,
}

pub const MEDIA_ORIGIN: &str = "http://yimusic-media.localhost";

impl Entry {
    pub fn public(&self) -> PublicTrack {
        PublicTrack {
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            artists: self.artists.clone(),
            album: self.album.clone(),
            duration: if self.duration > 0 {
                self.duration
            } else {
                self.precise_duration.round() as u64
            },
            cover: if self.has_cover {
                format!("{MEDIA_ORIGIN}/cover/{}", self.id)
            } else {
                self.remote_cover.clone()
            },
            color: self.color.clone(),
            secondary_color: self.secondary_color.clone(),
            bytes: self.bytes,
            has_lyrics: self.has_lyrics,
            downloaded_at: self.downloaded_at,
            offline_ready: true,
        }
    }

    pub fn mime(&self) -> &'static str {
        if self.ext == "m4a" {
            "audio/mp4"
        } else {
            "audio/webm"
        }
    }
}

pub struct Library {
    dir: PathBuf,
    entries: HashMap<String, Entry>,
    unreadable: bool,
    /// PFN-01: mutações em memória só gravam o índice em `flush`, no fim do
    /// job ou de um comando, em vez de reescrever/sincronizar por faixa.
    dirty: bool,
    /// Contador de gravações efetivas do índice (teste de lote PFN-01).
    writes: AtomicU64,
}

/// PFN-05: listagem única em `open`, indexada por id, para não varrer
/// `Vec<String>` com `format!` uma vez por entrada.
struct Listing {
    audio_names: HashSet<String>,
    /// DAT-25-08: nome em minúsculas -> nome real no disco. O NTFS não
    /// diferencia caixa, então o arquivo de um id existe mesmo com caixa
    /// diferente; o id em si nunca é normalizado.
    audio_lower: HashMap<String, String>,
    cover_ids: HashSet<String>,
    lyric_ids: HashSet<String>,
    /// Capas e letras em minúsculas, para casar sem diferenciar caixa.
    cover_lower: HashSet<String>,
    lyric_lower: HashSet<String>,
}

impl Listing {
    fn build(lists: &[Vec<String>]) -> Self {
        let audio_names: HashSet<String> = lists[1]
            .iter()
            .filter(|n| track_file_id(n, &["webm", "m4a"]).is_some())
            .cloned()
            .collect();
        let audio_lower = audio_names
            .iter()
            .map(|n| (n.to_lowercase(), n.clone()))
            .collect();
        let ids = |list: &[String], exts: &[&str]| -> HashSet<String> {
            list.iter()
                .filter_map(|n| track_file_id(n, exts).map(str::to_owned))
                .collect()
        };
        let cover_ids = ids(&lists[2], &["jpg"]);
        let lyric_ids = ids(&lists[3], &["json"]);
        let lower = |set: &HashSet<String>| set.iter().map(|s| s.to_lowercase()).collect();
        Self {
            audio_names,
            audio_lower,
            cover_lower: lower(&cover_ids),
            lyric_lower: lower(&lyric_ids),
            cover_ids,
            lyric_ids,
        }
    }

    fn has_cover(&self, id: &str) -> bool {
        self.cover_ids.contains(id) || self.cover_lower.contains(&id.to_lowercase())
    }

    fn has_lyrics(&self, id: &str) -> bool {
        self.lyric_ids.contains(id) || self.lyric_lower.contains(&id.to_lowercase())
    }
}

const INDEX_VERSION: u32 = 1;

fn names(dir: &Path) -> std::io::Result<Vec<String>> {
    match fs::read_dir(dir) {
        Ok(rd) => rd
            .map(|entry| {
                entry?
                    .file_name()
                    .into_string()
                    .map_err(|_| std::io::Error::other("nome de arquivo não UTF-8"))
            })
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn is_junk(name: &str) -> bool {
    name.ends_with(".part") || name.ends_with(".tmp")
}

fn track_file_id<'a>(name: &'a str, exts: &[&str]) -> Option<&'a str> {
    let (id, ext) = name.split_once('.')?;
    (is_video_id(id) && exts.contains(&ext)).then_some(id)
}

impl Library {
    pub fn open(dir: &Path) -> Self {
        let mut lib = Self {
            dir: dir.to_path_buf(),
            entries: HashMap::new(),
            unreadable: false,
            dirty: false,
            writes: AtomicU64::new(0),
        };
        let dirs = [
            lib.dir.clone(),
            lib.audio_dir(),
            lib.covers_dir(),
            lib.lyrics_dir(),
        ];
        let listed: Vec<Vec<String>> = match dirs.iter().map(|d| names(d)).collect() {
            Ok(listed) => listed,
            Err(e) => {
                tracing::warn!(
                    "downloads: não foi possível listar {}: {e}; biblioteca preservada",
                    dir.display()
                );
                lib.unreadable = true;
                return lib;
            }
        };
        for (d, list) in dirs.iter().zip(&listed) {
            for n in list.iter().filter(|n| is_junk(n)) {
                let _ = fs::remove_file(d.join(n));
            }
        }
        let listing = Listing::build(&listed);

        let mut dirty = false;
        let mut rebuilt = false;
        let mut parsed = None;
        match fs::read(lib.index_path()) {
            Ok(bytes) => match serde_json::from_slice::<IndexFile>(&bytes) {
                Ok(index) if index.version == INDEX_VERSION => parsed = Some(index),
                Ok(_) => {
                    tracing::warn!("downloads: versão de índice desconhecida; reconstruindo");
                    if !lib.quarantine_index() {
                        lib.unreadable = true;
                        return lib;
                    }
                    rebuilt = true;
                }
                Err(e) => {
                    tracing::warn!("downloads: index.json ilegível ({e}); reconstruindo");
                    if !lib.quarantine_index() {
                        lib.unreadable = true;
                        return lib;
                    }
                    rebuilt = true;
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => rebuilt = true,
            Err(e) => {
                tracing::warn!("downloads: falha ao ler index.json ({e}); biblioteca preservada");
                lib.unreadable = true;
                return lib;
            }
        }

        if rebuilt {
            lib.rebuild_entries(&listed, &listing, &HashSet::new());
            dirty = !lib.entries.is_empty();
        } else if let Some(index) = parsed {
            // Nomes de áudio (minúsculas) já atribuídos a uma entrada. Quem
            // casa exatamente com o nome no disco tem prioridade.
            let mut claimed: HashSet<String> = HashSet::new();
            let mut fuzzy: Vec<(String, Entry)> = Vec::new();
            for raw in index.tracks {
                let Ok(mut e) = serde_json::from_value::<Entry>(raw) else {
                    dirty = true;
                    continue;
                };
                if !is_video_id(&e.id) {
                    dirty = true;
                    continue;
                }
                e.ext = if e.ext == "m4a" { "m4a" } else { "webm" }.into();
                let name = format!("{}.{}", e.id, e.ext);
                let lower = name.to_lowercase();
                if listing.audio_names.contains(&name) {
                    // Mesmo id sem diferenciar caixa com outra extensão: a
                    // segunda reivindicação também é recusada (arquivo fica).
                    if !claimed.insert(e.id.to_lowercase()) {
                        tracing::warn!(
                            "downloads: {} disputa o id de outra entrada (só difere na caixa); entrada descartada, arquivo mantido",
                            e.id
                        );
                        dirty = true;
                        continue;
                    }
                    e.has_cover = listing.has_cover(&e.id);
                    e.has_lyrics = listing.has_lyrics(&e.id);
                    lib.entries.insert(e.id.clone(), e);
                } else if listing.audio_lower.contains_key(&lower) {
                    fuzzy.push((e.id.to_lowercase(), e));
                } else {
                    dirty = true;
                }
            }
            for (lower, mut e) in fuzzy {
                // Um arquivo, um dono: dois ids que só diferem na caixa não
                // podem apontar para o mesmo áudio (remover um apagaria o do
                // outro). A entrada extra sai do índice; o arquivo fica.
                if !claimed.insert(lower) {
                    tracing::warn!(
                        "downloads: {} disputa o áudio de outro id (só difere na caixa); entrada descartada, arquivo mantido",
                        e.id
                    );
                    dirty = true;
                    continue;
                }
                e.has_cover = listing.has_cover(&e.id);
                e.has_lyrics = listing.has_lyrics(&e.id);
                lib.entries.insert(e.id.clone(), e);
            }
            // DAT-25-02: áudio válido fora do índice (flush perdido no
            // fechamento) é reconstruído, não apagado.
            let before = lib.entries.len();
            lib.rebuild_entries(&listed, &listing, &claimed);
            let recovered = lib.entries.len() - before;
            if recovered > 0 {
                tracing::warn!("downloads: {recovered} faixa(s) fora do índice reconstruída(s)");
                dirty = true;
            }
            // Capa e letra órfãs só saem se nenhum id casar, sem diferenciar caixa.
            let ids_lower: HashSet<String> = lib.entries.keys().map(|k| k.to_lowercase()).collect();
            let sweeps: [(usize, &[&str]); 2] = [(2, &["jpg"]), (3, &["json"])];
            for (i, exts) in sweeps {
                for n in &listed[i] {
                    if track_file_id(n, exts)
                        .is_some_and(|id| !ids_lower.contains(&id.to_lowercase()))
                    {
                        let _ = fs::remove_file(dirs[i].join(n));
                    }
                }
            }
        }
        if dirty {
            // `flush` só grava com `self.dirty`; sem isto a reconstrução
            // ficava só em memória e o `Drop` também pulava a gravação.
            lib.dirty = true;
            if let Err(e) = lib.flush() {
                tracing::warn!("downloads: falha ao regravar index.json: {e}");
            }
        }
        lib
    }

    fn quarantine_index(&self) -> bool {
        let corrupt = self.dir.join("index.json.corrupt");
        let _ = fs::remove_file(&corrupt);
        match fs::rename(self.index_path(), &corrupt) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("downloads: não foi possível preservar index.json: {e}");
                false
            }
        }
    }

    fn rebuild_entries(
        &mut self,
        listed: &[Vec<String>],
        listing: &Listing,
        claimed: &HashSet<String>,
    ) {
        for name in &listed[1] {
            let Some(id) = track_file_id(name, &["webm", "m4a"]) else {
                continue;
            };
            // Um id (sem diferenciar caixa) tem um só dono, entre extensões
            // e entre arquivos reconstruídos.
            let lower = id.to_lowercase();
            if self.entries.contains_key(id)
                || claimed.contains(&lower)
                || self.entries.keys().any(|k| k.to_lowercase() == lower)
            {
                continue;
            }
            let Ok(meta) = fs::metadata(self.audio_dir().join(name)) else {
                continue;
            };
            let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("webm");
            let bytes = meta.len();
            let downloaded_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            let has_cover = listing.has_cover(id);
            let has_lyrics = listing.has_lyrics(id);
            self.entries.insert(
                id.to_owned(),
                Entry {
                    id: id.to_owned(),
                    title: id.to_owned(),
                    ext: ext.to_owned(),
                    mime_type: if ext == "m4a" {
                        "audio/mp4".into()
                    } else {
                        "audio/webm".into()
                    },
                    bytes,
                    has_cover,
                    has_lyrics,
                    downloaded_at,
                    ..Entry::default()
                },
            );
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn audio_dir(&self) -> PathBuf {
        self.dir.join("audio")
    }
    pub fn covers_dir(&self) -> PathBuf {
        self.dir.join("covers")
    }
    pub fn lyrics_dir(&self) -> PathBuf {
        self.dir.join("lyrics")
    }
    fn index_path(&self) -> PathBuf {
        self.dir.join("index.json")
    }
    pub fn cover_path(&self, id: &str) -> PathBuf {
        self.covers_dir().join(format!("{id}.jpg"))
    }
    pub fn lyrics_path(&self, id: &str) -> PathBuf {
        self.lyrics_dir().join(format!("{id}.json"))
    }
    pub fn part_path(&self, id: &str) -> PathBuf {
        self.audio_dir().join(format!("{id}.part"))
    }
    pub fn audio_path(&self, id: &str, ext: &str) -> PathBuf {
        self.audio_dir().join(format!("{id}.{ext}"))
    }

    pub fn save(&self) -> std::io::Result<()> {
        if self.unreadable {
            return Err(std::io::Error::other(
                "biblioteca de downloads em modo somente leitura",
            ));
        }
        let mut tracks: Vec<&Entry> = self.entries.values().collect();
        tracks.sort_by(|a, b| a.downloaded_at.cmp(&b.downloaded_at).then(a.id.cmp(&b.id)));
        let body = serde_json::json!({ "version": 1, "tracks": tracks });
        let result = write_atomic(&self.index_path(), body.to_string().as_bytes());
        if result.is_ok() {
            self.writes.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    pub fn write_count(&self) -> u64 {
        self.writes.load(Ordering::Relaxed)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// PFN-01: grava o índice em lote. Chamar no fim do job/comando; chamadas
    /// repetidas sem mutação não reescrevem o arquivo.
    pub fn flush(&mut self) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        self.save()?;
        self.dirty = false;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.get(id)
    }

    pub fn audio_file(&self, id: &str) -> Option<(PathBuf, &Entry)> {
        let e = self.entries.get(id)?;
        let p = self.audio_path(id, &e.ext);
        p.is_file().then_some((p, e))
    }

    pub fn total_bytes(&self) -> u64 {
        self.entries.values().map(|e| e.bytes).sum()
    }

    pub fn public_tracks(&self) -> Vec<PublicTrack> {
        let mut list: Vec<&Entry> = self.entries.values().collect();
        list.sort_by(|a, b| b.downloaded_at.cmp(&a.downloaded_at).then(a.id.cmp(&b.id)));
        list.into_iter().map(Entry::public).collect()
    }

    pub fn insert(&mut self, e: Entry) -> std::io::Result<()> {
        // DAT-01: nunca aceitar entrada que não poderá ser persistida.
        self.ensure_writable()?;
        // PFN-01: sem I/O por faixa. O crash antes do `flush` perde apenas os
        // metadados ricos desta entrada; o áudio no disco é reconstruído no
        // próximo `open` com id/ext/bytes (título volta a ser o id).
        self.entries.insert(e.id.clone(), e);
        self.dirty = true;
        Ok(())
    }

    fn ensure_writable(&self) -> std::io::Result<()> {
        if self.unreadable {
            return Err(std::io::Error::other(
                "biblioteca de downloads em modo somente leitura",
            ));
        }
        Ok(())
    }

    fn remove_files(&self, id: &str) {
        // DAT-25-10: o id vira nome de arquivo; só ids válidos chegam ao disco.
        if !is_video_id(id) {
            return;
        }
        // No NTFS `AbC…` e `abc…` são o mesmo arquivo: se outra entrada ainda
        // tem o mesmo id sem diferenciar caixa, os arquivos são dela.
        let lower = id.to_lowercase();
        if self
            .entries
            .keys()
            .any(|k| k != id && k.to_lowercase() == lower)
        {
            tracing::warn!("downloads: arquivos de {id} pertencem a outra entrada; mantidos");
            return;
        }
        self.delete_files(id);
    }

    fn delete_files(&self, id: &str) -> bool {
        if !is_video_id(id) {
            return true;
        }
        let files = [
            self.audio_path(id, "webm"),
            self.audio_path(id, "m4a"),
            self.audio_path(id, "part"),
            self.cover_path(id),
            self.lyrics_path(id),
        ];
        let mut gone = true;
        for file in files {
            if let Err(e) = fs::remove_file(&file) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("downloads: arquivo de {id} não foi apagado: {e}");
                    gone = false;
                }
            }
        }
        gone
    }

    pub fn remove(&mut self, id: &str) {
        if self.entries.remove(id).is_some() {
            self.dirty = true;
        }
        self.remove_files(id);
    }

    pub fn clear(&mut self) {
        let kept: HashSet<String> = self
            .entries
            .keys()
            .filter(|id| !self.delete_files(id))
            .cloned()
            .collect();
        if kept.len() != self.entries.len() {
            self.dirty = true;
        }
        self.entries.retain(|id, _| kept.contains(id));
    }

    pub fn wipe(&mut self) -> bool {
        self.entries.clear();
        self.dirty = false;
        !self.dir.exists() || fs::remove_dir_all(&self.dir).is_ok()
    }

    pub fn apply_quota(&mut self, quota_bytes: u64, protected: &[&str]) -> Vec<String> {
        let list: Vec<&Entry> = self.entries.values().collect();
        let ids = plan_quota_eviction(&list, quota_bytes, protected);
        for id in &ids {
            self.entries.remove(id);
            self.remove_files(id);
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        ids
    }

    pub fn read_lyrics(&self, id: &str) -> Option<LyricsData> {
        if !is_video_id(id) {
            return None;
        }
        let data: LyricsData =
            serde_json::from_slice(&fs::read(self.lyrics_path(id)).ok()?).ok()?;
        (!data.lines.is_empty()).then_some(data)
    }

    pub fn write_lyrics(&self, id: &str, data: &LyricsData) -> bool {
        !data.lines.is_empty()
            && serde_json::to_vec(data)
                .ok()
                .is_some_and(|b| write_atomic(&self.lyrics_path(id), &b).is_ok())
    }

    pub fn set_has_lyrics(&mut self, id: &str) {
        if let Some(e) = self.entries.get_mut(id) {
            if !e.has_lyrics {
                e.has_lyrics = true;
                self.dirty = true;
            }
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // PFN-01: último lote pendente não pode se perder no fechamento. Falha
        // aqui é best-effort; o áudio no disco permite reconstruir o índice.
        if self.dirty && !self.unreadable {
            if let Err(e) = self.save() {
                tracing::error!("downloads: índice não foi gravado no fechamento: {e}");
            }
        }
    }
}

pub fn plan_quota_eviction(tracks: &[&Entry], quota_bytes: u64, protected: &[&str]) -> Vec<String> {
    if quota_bytes == 0 {
        return Vec::new();
    }
    let mut used: u64 = tracks.iter().map(|t| t.bytes).sum();
    if used <= quota_bytes {
        return Vec::new();
    }
    let mut removable: Vec<&&Entry> = tracks
        .iter()
        .filter(|t| !protected.contains(&t.id.as_str()))
        .collect();
    removable.sort_by(|a, b| a.downloaded_at.cmp(&b.downloaded_at).then(a.id.cmp(&b.id)));
    let mut out = Vec::new();
    for t in removable {
        if used <= quota_bytes {
            break;
        }
        out.push(t.id.clone());
        used = used.saturating_sub(t.bytes);
    }
    out
}

pub fn is_valid_audio_header(buf: &[u8]) -> bool {
    buf.len() >= 12 && (buf[..4] == [0x1a, 0x45, 0xdf, 0xa3] || &buf[4..8] == b"ftyp")
}

/// Acumula até 12 bytes iniciais de stream e valida quando completos.
/// Retorna `Some(false)` assim que os 12 bytes forem recebidos e não baterem com WebM/MP4.
fn probe_audio_header(probe: &mut Vec<u8>, chunk: &[u8]) -> Option<bool> {
    if probe.len() >= 12 {
        return Some(true);
    }
    let need = 12 - probe.len();
    let take = chunk.len().min(need);
    probe.extend_from_slice(&chunk[..take]);
    if probe.len() < 12 {
        return None;
    }
    Some(is_valid_audio_header(probe))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub url: String,
    pub itag: u32,
    pub clen: u64,
    pub dur: f64,
    pub mime: String,
}

fn googlevideo(url: &str) -> Option<reqwest::Url> {
    let u = reqwest::Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let ok = u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && host.ends_with(".googlevideo.com")
        && u.path() == "/videoplayback";
    ok.then_some(u)
}

pub fn candidate_from_url(url: &str) -> Option<Candidate> {
    if url.len() > 8192 {
        return None;
    }
    let u = googlevideo(url)?;
    let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
    let mime = q.get("mime")?.clone();
    let auth = ["pot", "sig", "lsig", "n"]
        .iter()
        .any(|k| q.contains_key(*k));
    if !mime.starts_with("audio/") || !auth {
        return None;
    }
    let num = |k: &str| {
        q.get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
    };
    Some(Candidate {
        url: url.to_owned(),
        itag: num("itag").unwrap_or(0.0) as u32,
        clen: num("clen").unwrap_or(0.0) as u64,
        dur: num("dur").unwrap_or(0.0),
        mime,
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StreamMeta {
    pub clens: Vec<u64>,
    pub length_seconds: f64,
    pub precise_duration: f64,
    pub lkfs: Option<f64>,
}

pub fn choose_candidate<'a>(list: &'a [Candidate], meta: &StreamMeta) -> Option<&'a Candidate> {
    let valid = |c: &&Candidate| {
        if !meta.clens.is_empty() && c.clen > 0 {
            return meta.clens.contains(&c.clen);
        }
        if meta.length_seconds > 0.0 && c.dur > 0.0 {
            if meta.length_seconds > 15.0 && c.dur <= 15.0 {
                return false;
            }
            return (c.dur - meta.length_seconds).abs() <= 2.5;
        }
        false
    };
    let score = |c: &Candidate| {
        let base = match c.itag {
            251 => 300.0,
            140 => 200.0,
            _ => 100.0,
        };
        base + c.clen as f64 / 1e8
    };
    list.iter()
        .filter(valid)
        .max_by(|a, b| score(a).total_cmp(&score(b)))
}

pub fn clean_stream_url(url: &str) -> Option<String> {
    let mut u = googlevideo(url)?;
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .into_owned()
        .filter(|(k, _)| !["ump", "sabr", "rn", "rbuf", "range"].contains(&k.as_str()))
        .collect();
    u.query_pairs_mut().clear().extend_pairs(kept);
    Some(u.into())
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum DlError {
    #[error("Cancelado")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

fn fail(msg: &str) -> DlError {
    DlError::Failed(msg.into())
}

pub async fn download_audio(
    http: &reqwest::Client,
    url: &str,
    clen: u64,
    part: &Path,
    dest: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<u64, DlError> {
    if clen > MAX_AUDIO_BYTES {
        return Err(fail(
            "Arquivo de áudio excede o limite de segurança (250 MB).",
        ));
    }
    let clean = clean_stream_url(url).ok_or_else(|| fail("Stream de áudio inválido."))?;
    if !crate::containment::url_allowed(&clean) {
        return Err(fail("Downloads do YouTube desativados nesta versão."));
    }
    let result = stream_audio(http, &clean, clen, part, cancel, progress).await;
    match result {
        Ok(bytes) => {
            // DAT-25-07: o áudio só conta como baixado com o rename no disco.
            crate::util::rename_durable(part, dest).map_err(|e| DlError::Failed(e.to_string()))?;
            // Só remove a variante antiga depois que o novo arquivo está no
            // lugar; se o rename falhar, a faixa antiga continua utilizável.
            for ext in ["webm", "m4a"] {
                let other = dest.with_extension(ext);
                if other != dest {
                    let _ = tokio::fs::remove_file(other).await;
                }
            }
            Ok(bytes)
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(part).await;
            Err(e)
        }
    }
}

/// PFN-06: um único GET em streaming (com retomada por `Range` só após erro)
/// e escrita assíncrona com buffer de 8 MiB, em vez de um GET por MiB no
/// runtime.
async fn stream_audio(
    http: &reqwest::Client,
    url: &str,
    clen: u64,
    part: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<u64, DlError> {
    if let Some(d) = part.parent() {
        tokio::fs::create_dir_all(d)
            .await
            .map_err(|e| DlError::Failed(e.to_string()))?;
    }
    let file = tokio::fs::File::create(part)
        .await
        .map_err(|e| DlError::Failed(e.to_string()))?;
    let mut writer = tokio::io::BufWriter::with_capacity(DOWNLOAD_BUFFER_BYTES, file);
    let mut offset: u64 = 0;
    let mut attempts: u32 = 0;
    let mut resets: u32 = 0;
    let mut last = String::from("Falha ao baixar áudio.");
    // O cabeçalho pode chegar picado em vários chunks (ou em respostas
    // `Range` seguidas); acumula os 12 primeiros bytes antes de julgar.
    let mut header_probe: Vec<u8> = Vec::with_capacity(12);
    let mut header_ok = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DlError::Cancelled);
        }
        if clen > 0 && offset >= clen {
            break;
        }
        let mut req = http.get(url);
        if offset > 0 {
            req = req.header("Range", format!("bytes={offset}-"));
        }
        let res = req.send().await;
        let mut res = match res {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last = format!("Servidor de mídia respondeu HTTP {}", r.status().as_u16());
                attempts += 1;
                if attempts > 3 {
                    return Err(DlError::Failed(last));
                }
                tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempts)))
                    .await;
                continue;
            }
            Err(e) => {
                last = e.to_string();
                attempts += 1;
                if attempts > 3 {
                    return Err(DlError::Failed(last));
                }
                tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempts)))
                    .await;
                continue;
            }
        };
        // Retomada só vale se o servidor confirmar o offset pedido. Sem isto,
        // um proxy/CDN que devolve outro trecho é concatenado ao `.part`.
        if offset > 0 && res.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            let start = res
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(content_range_start);
            if start != Some(offset) {
                return Err(fail("Servidor de mídia retomou em offset inesperado."));
            }
        }
        // Um servidor/proxy que ignora `Range` devolve 200 com o corpo inteiro;
        // nesse caso recomeçamos do zero para não duplicar bytes. `set_len`
        // não move o cursor: sem `seek(Start(0))` o arquivo ficaria com um
        // prefixo de zeros. Só um reset é aceito para não girar em falso.
        if offset > 0 && res.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            if resets >= 1 {
                return Err(fail("Servidor de mídia não retomou o download."));
            }
            resets += 1;
            writer
                .flush()
                .await
                .map_err(|e| DlError::Failed(e.to_string()))?;
            writer
                .get_mut()
                .set_len(0)
                .await
                .map_err(|e| DlError::Failed(e.to_string()))?;
            writer
                .get_mut()
                .seek(SeekFrom::Start(0))
                .await
                .map_err(|e| DlError::Failed(e.to_string()))?;
            offset = 0;
            header_probe.clear();
            header_ok = false;
            attempts += 1;
            if attempts > 3 {
                return Err(DlError::Failed(last));
            }
        }
        let mut got: u64 = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(DlError::Cancelled);
            }
            let chunk = match res.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(e) => {
                    last = e.to_string();
                    break;
                }
            };
            if !header_ok {
                match probe_audio_header(&mut header_probe, &chunk) {
                    Some(true) => header_ok = true,
                    Some(false) => return Err(fail("Formato de mídia inválido recebido.")),
                    None => {}
                }
            }
            if offset.saturating_add(chunk.len() as u64) > MAX_AUDIO_BYTES {
                return Err(fail("Download excedeu o tamanho máximo permitido."));
            }
            writer
                .write_all(&chunk)
                .await
                .map_err(|e| DlError::Failed(e.to_string()))?;
            offset += chunk.len() as u64;
            got += chunk.len() as u64;
            progress(offset);
            if clen > 0 && offset >= clen {
                break;
            }
        }
        writer
            .flush()
            .await
            .map_err(|e| DlError::Failed(e.to_string()))?;
        if clen == 0 {
            if got == 0 {
                return Err(fail("Download de áudio incompleto."));
            }
            break;
        }
        if offset >= clen {
            break;
        }
        attempts += 1;
        if attempts > 3 {
            return Err(DlError::Failed(last));
        }
        tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempts))).await;
    }
    if offset < 8192 || (clen > 0 && offset != clen) {
        return Err(fail("Download de áudio incompleto."));
    }
    let file = writer.into_inner();
    file.sync_all()
        .await
        .map_err(|e| DlError::Failed(e.to_string()))?;
    Ok(offset)
}

#[derive(Debug, PartialEq)]
pub struct MediaSlice {
    pub status: u16,
    pub start: u64,
    pub end: u64,
    pub total: u64,
}

pub fn plan_media_slice(range: Option<&str>, total: u64) -> MediaSlice {
    let bad = MediaSlice {
        status: 416,
        start: 0,
        end: 0,
        total,
    };
    let Some(range) = range else {
        let end = (total - 1).min(MEDIA_CHUNK_BYTES * 4 - 1);
        let status = if end + 1 == total { 200 } else { 206 };
        return MediaSlice {
            status,
            start: 0,
            end,
            total,
        };
    };
    let Some((a, b)) = range
        .trim()
        .strip_prefix("bytes=")
        .and_then(|r| r.split_once('-'))
    else {
        return bad;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if !digits(a) || !(b.is_empty() || digits(b)) {
        return bad;
    }
    let Ok(start) = a.parse::<u64>() else {
        return bad;
    };
    if start >= total {
        return bad;
    }
    let wanted = if b.is_empty() {
        total - 1
    } else {
        b.parse::<u64>().unwrap_or(u64::MAX).min(total - 1)
    };
    if wanted < start {
        return bad;
    }
    let end = wanted.min(start + MEDIA_CHUNK_BYTES - 1);
    MediaSlice {
        status: 206,
        start,
        end,
        total,
    }
}

pub fn read_slice(path: &Path, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
    if end < start {
        return Err(std::io::Error::other("faixa de bytes inválida"));
    }
    let len = end
        .checked_sub(start)
        .and_then(|d| d.checked_add(1))
        .ok_or_else(|| std::io::Error::other("faixa de bytes grande demais"))?;
    let len =
        usize::try_from(len).map_err(|_| std::io::Error::other("faixa de bytes grande demais"))?;
    let mut f = fs::File::open(path)?;
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(len);
    f.take(len as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Início declarado em `Content-Range: bytes <start>-<end>/<total>`.
fn content_range_start(header: &str) -> Option<u64> {
    header
        .strip_prefix("bytes ")?
        .split_once('-')?
        .0
        .parse()
        .ok()
}

/// Cabeçalho `Content-Range` de uma fatia já lida. Devolve `None` quando o
/// buffer veio vazio ou fora do arquivo, evitando o underflow de `len - 1`.
pub fn content_range_header(start: u64, len: usize, total: u64) -> Option<String> {
    let len = u64::try_from(len).ok()?;
    let last = len.checked_sub(1)?;
    let end = start.checked_add(last)?;
    (end < total).then(|| format!("bytes {start}-{end}/{total}"))
}

pub use yimusic_types::safe_file_stem;

fn escape_html_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Página do player offline. Título, artista e álbum vão em `data-*` para o
/// preload preencher o `MediaSession` (controles de mídia do Windows); a capa
/// fica de fora porque a rota `/cover/` é só da janela principal (TAU-03).
pub fn offline_player_html(e: &Entry, token: &str) -> String {
    let lkfs = e
        .lkfs
        .filter(|v| v.is_finite())
        .map(|v| v.to_string())
        .unwrap_or_default();
    let dur = Some(e.precise_duration)
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v.to_string())
        .unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>YiMusic Offline</title></head><body>\
         <video id=\"offline-video\" src=\"{MEDIA_ORIGIN}/audio/{id}?t={token}\" data-offline=\"1\" data-lkfs=\"{lkfs}\" \
         data-duration=\"{dur}\" data-title=\"{title}\" data-artist=\"{artist}\"          data-album=\"{album}\" preload=\"auto\"></video></body></html>",
        id = e.id,
        token = token,
        title = escape_html_attr(&e.title),
        artist = escape_html_attr(&e.artist),
        album = escape_html_attr(&e.album),
    )
}

fn read_index(dir: &Path) -> Option<IndexFile> {
    let bytes = fs::read(dir.join("index.json")).ok()?;
    let index = serde_json::from_slice::<IndexFile>(&bytes).ok()?;
    (index.version == INDEX_VERSION).then_some(index)
}

fn track_id(track: &Value) -> Option<&str> {
    track.get("id")?.as_str().filter(|id| is_video_id(id))
}

fn audio_names(dir: &Path) -> Vec<String> {
    names(&dir.join("audio"))
        .unwrap_or_default()
        .into_iter()
        .filter(|n| track_file_id(n, &["webm", "m4a"]).is_some() && !is_junk(n))
        .collect()
}

fn audio_ext(name: &str) -> &str {
    name.rsplit_once('.').map_or("webm", |(_, ext)| ext)
}

/// Garante que o índice cobre todos os áudios existentes (inclusive os que o
/// legado não listava), com `ext`/`bytes` iguais ao arquivo real. Sem isso a
/// `Library::open(target)` descartaria entradas e apagaria os órfãos.
fn ensure_index_coverage(mut index: IndexFile, dirs: &[&Path]) -> IndexFile {
    index.version = INDEX_VERSION;
    let mut by_id: HashMap<String, Value> = index
        .tracks
        .drain(..)
        .filter_map(|t| {
            let id = track_id(&t)?.to_owned();
            Some((id, t))
        })
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    for dir in dirs {
        for name in audio_names(dir) {
            let Some(id) = track_file_id(&name, &["webm", "m4a"]) else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            let path = dir.join("audio").join(&name);
            let bytes = fs::metadata(&path).map_or(0, |m| m.len());
            let downloaded_at = fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            let ext = audio_ext(&name);
            let entry = by_id.entry(id.to_owned()).or_insert_with(|| {
                serde_json::json!({
                    "id": id,
                    "title": id,
                    "artist": "",
                    "ext": ext,
                    "bytes": bytes,
                    "downloadedAt": downloaded_at
                })
            });
            entry["ext"] = Value::String(ext.to_owned());
            entry["bytes"] = Value::Number(bytes.into());
            entry["mimeType"] = Value::String(if ext == "m4a" {
                "audio/mp4".into()
            } else {
                "audio/webm".into()
            });
        }
    }
    let mut tracks: Vec<Value> = by_id.into_values().collect();
    tracks.sort_by_key(|t| track_id(t).unwrap_or("").to_owned());
    index.tracks = tracks;
    index
}

fn merge_indexes(target: Option<IndexFile>, legacy: Option<IndexFile>) -> IndexFile {
    let mut seen = HashSet::new();
    let mut tracks = Vec::new();
    for index in [target, legacy].into_iter().flatten() {
        for track in index.tracks {
            if let Some(id) = track_id(&track) {
                if seen.insert(id.to_owned()) {
                    tracks.push(track);
                }
            }
        }
    }
    IndexFile {
        version: INDEX_VERSION,
        tracks,
    }
}

fn files_equal(a: &Path, b: &Path) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let (Ok(ma), Ok(mb)) = (fa.metadata(), fb.metadata()) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let mut ba = [0u8; 64 * 1024];
    let mut bb = [0u8; 64 * 1024];
    loop {
        let na = match fa.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match fb.read(&mut bb) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

/// Índice do destino precisa listar cada áudio (com a mesma extensão) tanto do
/// legado quanto do próprio destino.
fn index_covers_audio(index: &IndexFile, dir: &Path) -> bool {
    let entries: HashSet<(&str, &str)> = index
        .tracks
        .iter()
        .filter_map(|t| Some((track_id(t)?, t.get("ext")?.as_str()?)))
        .collect();
    audio_names(dir).iter().all(|name| {
        track_file_id(name, &["webm", "m4a"])
            .is_some_and(|id| entries.contains(&(id, audio_ext(name))))
    })
}

/// Marca a migração concluída somente depois de o destino ter o índice
/// cobrindo todos os áudios do legado/destino e todos os arquivos copiados com
/// conteúdo idêntico. Sem essa validação uma cópia interrompida seria aceita
/// como definitiva e o legado ficaria ignorado.
pub fn migration_complete(legacy: &Path, target: &Path) -> bool {
    fn all_present(from: &Path, to: &Path) -> bool {
        if !from.exists() {
            return true;
        }
        let Ok(rd) = fs::read_dir(from) else {
            return false;
        };
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !is_junk(n))
            .collect();
        names.sort();
        names
            .iter()
            .all(|n| files_equal(&from.join(n), &to.join(n)))
    }
    let has_audio = !audio_names(legacy).is_empty() || !audio_names(target).is_empty();
    let Some(index) = read_index(target) else {
        return !has_audio
            && ["audio", "covers", "lyrics"]
                .iter()
                .all(|d| all_present(&legacy.join(d), &target.join(d)));
    };
    index_covers_audio(&index, legacy)
        && index_covers_audio(&index, target)
        && ["audio", "covers", "lyrics"]
            .iter()
            .all(|d| all_present(&legacy.join(d), &target.join(d)))
}

/// Copia a biblioteca antiga para o destino, mescla os índices por id e valida
/// sem apagar o legado. O chamador deve trocar a `Library` aberta para o
/// destino antes de remover a pasta antiga; uma falha deixa o legado intacto.
pub fn stage_library_copy(legacy: &Path, target: &Path) -> std::io::Result<bool> {
    if !legacy.exists() {
        return Ok(false);
    }
    if target.exists() && migration_complete(legacy, target) {
        return Ok(true);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let target_index = read_index(target);
    let legacy_index = read_index(legacy);
    // Sempre copia do legado (não confia em tamanho igual); o index.json é
    // mesclado separadamente para não apagar faixas que só existem no destino.
    copy_library_files(legacy, target)?;
    let merged =
        ensure_index_coverage(merge_indexes(target_index, legacy_index), &[target, legacy]);
    let body = serde_json::to_vec(&merged).map_err(std::io::Error::other)?;
    write_atomic(&target.join("index.json"), &body)?;
    if !migration_complete(legacy, target) {
        return Err(std::io::Error::other("migração de downloads incompleta"));
    }
    Ok(true)
}

/// Migração síncrona completa (rename/cópia + validação + remoção). Usada por
/// testes e chamadores sem worker concorrente; o app usa
/// `stage_library_copy` e só remove o legado depois do swap da `Library`.
pub fn migrate_library_dir(legacy: &Path, target: &Path) -> std::io::Result<bool> {
    if !legacy.exists() {
        return Ok(false);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if !target.exists() && fs::rename(legacy, target).is_ok() {
        return Ok(true);
    }
    // Rename falhou (volume diferente/bloqueio) ou o destino já é parcial:
    // copia o que falta e valida antes de apagar qualquer coisa do legado.
    if !stage_library_copy(legacy, target)? {
        return Ok(false);
    }
    Ok(fs::remove_dir_all(legacy).is_ok())
}

fn copy_library_files(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_library_files(&src, &dst)?;
        } else if entry.file_name() != "index.json" {
            // Copia sempre do legado: igualdade de tamanho não prova conteúdo.
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(id: &str, bytes: u64, at: u64) -> Entry {
        Entry {
            id: id.into(),
            bytes,
            downloaded_at: at,
            ext: "webm".into(),
            ..Entry::default()
        }
    }

    #[test]
    fn sanitizes_track() {
        let t = sanitize_track(&json!({
            "id": "BSTsnWoslP4", "title": " Get\u{0007} Lucky ", "duration": 248.6,
            "cover": "https://evil.com/x.jpg", "color": "#ABCDEF", "secondaryColor": "red",
            "artists": [{"name": "Artista", "id": "UC_bad"}, {"name": ""}]
        }))
        .unwrap();
        assert_eq!(t.title, "Get Lucky");
        assert_eq!(t.artist, "Artista desconhecido");
        assert_eq!(t.duration, 249);
        assert_eq!(t.cover, "");
        assert_eq!(t.color, "#abcdef");
        assert_eq!(t.secondary_color, "");
        assert_eq!(t.artists.len(), 1);
        assert_eq!(t.artists[0].id, "");
        assert!(sanitize_track(&json!({"id": "../../etc"})).is_none());
    }

    #[test]
    fn quota_removes_oldest_but_never_protected() {
        let (a, b, c) = (
            entry("aaaaaaaaaaa", 5, 1),
            entry("bbbbbbbbbbb", 5, 2),
            entry("ccccccccccc", 5, 3),
        );
        let list = [&c, &a, &b];
        assert_eq!(plan_quota_eviction(&list, 10, &[]), ["aaaaaaaaaaa"]);
        assert_eq!(
            plan_quota_eviction(&list, 10, &["aaaaaaaaaaa"]),
            ["bbbbbbbbbbb"]
        );
        assert_eq!(plan_quota_eviction(&list, 0, &[]), Vec::<String>::new());
        assert_eq!(plan_quota_eviction(&list, 15, &[]), Vec::<String>::new());
        assert_eq!(
            plan_quota_eviction(&list, 1, &["ccccccccccc"]),
            ["aaaaaaaaaaa", "bbbbbbbbbbb"]
        );
    }

    #[test]
    fn audio_magic() {
        assert!(is_valid_audio_header(&[
            0x1a, 0x45, 0xdf, 0xa3, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        assert!(is_valid_audio_header(b"\0\0\0\x20ftypdash"));
        assert!(!is_valid_audio_header(b"<html><body>"));
        assert!(!is_valid_audio_header(b"short"));
    }

    #[test]
    fn candidates_and_choice() {
        let base = "https://rr1---sn-x.googlevideo.com/videoplayback?pot=1&sabr=1&rn=2&ump=1";
        let c = |q: &str| candidate_from_url(&format!("{base}&{q}"));
        assert!(c("mime=video%2Fmp4&itag=137").is_none());
        assert!(
            candidate_from_url("https://evil.com/videoplayback?mime=audio%2Fwebm&pot=1").is_none()
        );
        assert!(
            candidate_from_url("https://x.googlevideo.com/videoplayback?mime=audio%2Fwebm")
                .is_none()
        );
        let opus = c("mime=audio%2Fwebm&itag=251&clen=4000000&dur=248.5").unwrap();
        let aac = c("mime=audio%2Fmp4&itag=140&clen=3900000&dur=248.5").unwrap();
        let ad = c("mime=audio%2Fwebm&itag=251&clen=200000&dur=12.0").unwrap();
        let list = vec![ad.clone(), aac.clone(), opus.clone()];
        let meta = StreamMeta {
            clens: vec![4_000_000, 3_900_000],
            ..StreamMeta::default()
        };
        assert_eq!(choose_candidate(&list, &meta), Some(&opus));
        let by_dur = StreamMeta {
            length_seconds: 249.0,
            ..StreamMeta::default()
        };
        assert_eq!(
            choose_candidate(&[ad.clone(), aac.clone()], &by_dur),
            Some(&aac)
        );
        assert_eq!(choose_candidate(&[ad], &by_dur), None);
        assert_eq!(choose_candidate(&list, &StreamMeta::default()), None);
        let clean = clean_stream_url(&opus.url).unwrap();
        assert!(!clean.contains("sabr") && !clean.contains("ump") && !clean.contains("rn="));
        assert!(clean.contains("pot=1") && clean.contains("itag=251"));
    }

    #[test]
    fn media_ranges() {
        let mb = 1024 * 1024;
        assert_eq!(
            plan_media_slice(Some("bytes=0-"), 10 * mb),
            MediaSlice {
                status: 206,
                start: 0,
                end: 2 * mb - 1,
                total: 10 * mb
            }
        );
        assert_eq!(plan_media_slice(Some("bytes=100-199"), 1000).end, 199);
        assert_eq!(plan_media_slice(Some("bytes=999-"), 1000).end, 999);
        assert_eq!(plan_media_slice(Some("bytes=1000-"), 1000).status, 416);
        assert_eq!(plan_media_slice(Some("bytes=-500"), 1000).status, 416);
        assert_eq!(plan_media_slice(Some("bytes=5-2"), 1000).status, 416);
        assert_eq!(plan_media_slice(Some("items=0-1"), 1000).status, 416);
        assert_eq!(
            plan_media_slice(None, 1000),
            MediaSlice {
                status: 200,
                start: 0,
                end: 999,
                total: 1000
            }
        );
        assert_eq!(plan_media_slice(None, 20 * mb).status, 206);
    }

    #[test]
    fn library_roundtrip_sweeps_orphans_and_junk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        {
            let mut lib = Library::open(&root);
            fs::create_dir_all(lib.audio_dir()).unwrap();
            fs::write(lib.audio_path("aaaaaaaaaaa", "webm"), b"x").unwrap();
            let mut e = entry("aaaaaaaaaaa", 1, 5);
            e.lkfs = Some(-9.5);
            lib.insert(e).unwrap();
            assert!(lib.write_lyrics(
                "aaaaaaaaaaa",
                &LyricsData {
                    synced: true,
                    lines: vec![yimusic_types::LyricLine {
                        time: 1.0,
                        text: "oi".into()
                    }]
                }
            ));
            fs::write(lib.audio_path("ooooooooooo", "m4a"), b"orphan").unwrap();
            fs::write(lib.part_path("bbbbbbbbbbb"), b"junk").unwrap();
            lib.insert(entry("zzzzzzzzzzz", 1, 6)).unwrap();
            lib.flush().unwrap();
        }
        let lib = Library::open(&root);
        assert!(lib
            .get("aaaaaaaaaaa")
            .is_some_and(|e| e.has_lyrics && e.lkfs == Some(-9.5)));
        assert!(lib.get("zzzzzzzzzzz").is_none());
        // DAT-25-02: áudio fora do índice volta como entrada, não é apagado.
        assert!(lib.get("ooooooooooo").is_some_and(|e| e.ext == "m4a"));
        assert!(lib.audio_path("ooooooooooo", "m4a").exists());
        assert!(!lib.part_path("bbbbbbbbbbb").exists());
        assert_eq!(lib.read_lyrics("aaaaaaaaaaa").unwrap().lines[0].text, "oi");
        assert_eq!(lib.public_tracks()[0].cover, "");
        fs::write(root.join("index.json"), b"{corrompido").unwrap();
        let lib2 = Library::open(&root);
        assert!(lib2.get("aaaaaaaaaaa").is_some());
        assert!(lib2.audio_path("aaaaaaaaaaa", "webm").exists());
        assert!(root.join("index.json.corrupt").exists());
    }

    #[test]
    fn open_keeps_entry_when_disk_name_differs_only_in_case() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        {
            let mut lib = Library::open(&root);
            fs::create_dir_all(lib.audio_dir()).unwrap();
            fs::write(lib.audio_path("AbCdEfGhIjK", "webm"), b"x").unwrap();
            lib.insert(entry("AbCdEfGhIjK", 1, 5)).unwrap();
            lib.flush().unwrap();
        }
        // Arquivo renomeado por fora só na caixa (NTFS aceita os dois nomes).
        let audio = root.join("audio");
        fs::rename(
            audio.join("AbCdEfGhIjK.webm"),
            audio.join("abcdefghijk.webm"),
        )
        .unwrap();
        let lib = Library::open(&root);
        // DAT-25-08: o id do índice é mantido exatamente; nada vira duplicata
        // em minúsculas e o áudio não é apagado.
        assert!(lib.get("AbCdEfGhIjK").is_some());
        assert!(lib.get("abcdefghijk").is_none());
        assert!(audio.join("abcdefghijk.webm").exists());
    }

    #[test]
    fn recovered_audio_is_written_to_index_and_owner_is_unique() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        {
            let mut lib = Library::open(&root);
            fs::create_dir_all(lib.audio_dir()).unwrap();
            fs::create_dir_all(lib.covers_dir()).unwrap();
            fs::write(lib.audio_path("abcdefghijk", "webm"), b"x").unwrap();
            lib.insert(entry("abcdefghijk", 1, 5)).unwrap();
            lib.insert(entry("AbCdEfGhIjK", 1, 6)).unwrap();
            lib.flush().unwrap();
            // Áudio novo, fora do índice, com capa em caixa diferente.
            fs::write(lib.audio_path("rrrrrrrrrrr", "webm"), b"y").unwrap();
            fs::write(lib.covers_dir().join("RRRRRRRRRRR.jpg"), b"c").unwrap();
        }
        let lib = Library::open(&root);
        // Um arquivo, um dono: fica quem casa exatamente com o nome no disco.
        assert!(lib.get("abcdefghijk").is_some());
        assert!(lib.get("AbCdEfGhIjK").is_none());
        assert!(lib.get("rrrrrrrrrrr").is_some_and(|e| e.has_cover));
        drop(lib);
        // A reconstrução foi gravada no índice, não só em memória.
        let index = fs::read_to_string(root.join("index.json")).unwrap();
        assert!(index.contains("rrrrrrrrrrr"));
        assert!(!index.contains("AbCdEfGhIjK"));
    }

    #[test]
    fn exact_case_twins_with_different_extensions_keep_one_owner() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        {
            let mut lib = Library::open(&root);
            fs::create_dir_all(lib.audio_dir()).unwrap();
            fs::write(lib.audio_path("AbCdEfGhIjK", "webm"), b"x").unwrap();
            fs::write(lib.audio_path("abcdefghijk", "m4a"), b"y").unwrap();
            let mut m4a = entry("abcdefghijk", 1, 6);
            m4a.ext = "m4a".into();
            lib.insert(entry("AbCdEfGhIjK", 1, 5)).unwrap();
            lib.insert(m4a).unwrap();
            lib.flush().unwrap();
        }
        let lib = Library::open(&root);
        let owners = ["AbCdEfGhIjK", "abcdefghijk"]
            .iter()
            .filter(|id| lib.get(id).is_some())
            .count();
        assert_eq!(owners, 1);
        // Nenhum arquivo é apagado na disputa.
        assert!(lib.audio_path("AbCdEfGhIjK", "webm").exists());
        assert!(lib.audio_path("abcdefghijk", "m4a").exists());
    }

    #[test]
    fn removing_case_twin_keeps_other_entry_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        let mut lib = Library::open(&root);
        fs::create_dir_all(lib.audio_dir()).unwrap();
        fs::write(lib.audio_path("abcdefghijk", "webm"), b"x").unwrap();
        lib.insert(entry("abcdefghijk", 1, 5)).unwrap();
        // Id descartado (só difere na caixa) não apaga o áudio da entrada que ficou.
        lib.remove("AbCdEfGhIjK");
        assert!(lib.audio_path("abcdefghijk", "webm").exists());
        lib.remove("abcdefghijk");
        assert!(!lib.audio_path("abcdefghijk", "webm").exists());
    }

    #[test]
    fn reads_electron_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("audio")).unwrap();
        fs::create_dir_all(root.join("covers")).unwrap();
        fs::write(root.join("audio/BSTsnWoslP4.m4a"), b"x").unwrap();
        fs::write(root.join("covers/BSTsnWoslP4.jpg"), b"x").unwrap();
        fs::write(
            root.join("index.json"),
            r#"{"version":1,"tracks":[{"id":"BSTsnWoslP4","title":"T","artist":"A","artists":[],"album":"","duration":0,
            "preciseDuration":164.956,"lkfs":null,"mimeType":"audio/mp4","ext":"m4a","bytes":3,"hasCover":false,
            "hasLyrics":true,"color":"","secondaryColor":"","remoteCover":"","downloadedAt":1700000000000}]}"#,
        )
        .unwrap();
        let lib = Library::open(root);
        let t = &lib.public_tracks()[0];
        assert_eq!(t.duration, 165);
        assert_eq!(t.cover, "http://yimusic-media.localhost/cover/BSTsnWoslP4");
        assert!(!t.has_lyrics);
        let html = offline_player_html(lib.get("BSTsnWoslP4").unwrap(), "tok123");
        assert!(html.contains("data-lkfs=\"\"") && html.contains("data-duration=\"164.956\""));
        assert!(html.contains("/audio/BSTsnWoslP4?t=tok123"));
    }

    #[test]
    fn offline_html_escapes_metadata() {
        let mut e = entry("aaaaaaaaaaa", 100, 1);
        e.title = "Track \"A\" & <B>".into();
        e.artist = "Artista".into();
        e.album = "Álbum".into();
        e.has_cover = true;
        let html = offline_player_html(&e, "tok");
        assert!(html.contains("data-title=\"Track &quot;A&quot; &amp; &lt;B&gt;\""));
        assert!(html.contains("data-artist=\"Artista\""));
        assert!(html.contains("data-album=\"Álbum\""));
        assert!(!html.contains("/cover/"));
    }

    #[test]
    fn export_names_avoid_windows_reserved_and_trailing_dots() {
        assert_eq!(safe_file_stem("A/B:C?", "fallback"), "A B C");
        assert_eq!(safe_file_stem("  nome... ", "fallback"), "nome");
        assert_eq!(safe_file_stem("CON", "dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(safe_file_stem("aux.txt", "dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(safe_file_stem("COM9.lrc", "id"), "id");
        assert_eq!(safe_file_stem("lpt10", "id"), "lpt10");
        assert_eq!(safe_file_stem("...", "id"), "id");
        assert_eq!(safe_file_stem(&"x".repeat(120), "id").len(), 80);
    }

    #[test]
    fn content_range_rejects_empty_and_overflow() {
        assert_eq!(
            content_range_header(10, 5, 100).as_deref(),
            Some("bytes 10-14/100")
        );
        assert_eq!(content_range_header(10, 0, 100), None);
        assert_eq!(content_range_header(u64::MAX, 2, u64::MAX), None);
        assert_eq!(content_range_header(100, 1, 100), None);
    }

    #[test]
    fn content_range_start_is_strict() {
        assert_eq!(content_range_start("bytes 10-14/100"), Some(10));
        assert_eq!(content_range_start("bytes 0-0/1"), Some(0));
        assert_eq!(content_range_start("Bytes 10-14/100"), None);
        assert_eq!(content_range_start("bytes */100"), None);
        assert_eq!(content_range_start("items 10-14/100"), None);
    }

    #[test]
    fn stage_merges_target_and_legacy_indexes() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        fs::create_dir_all(legacy.join("audio")).unwrap();
        fs::write(legacy.join("audio/aaaaaaaaaaa.webm"), b"aaaa").unwrap();
        let mut old = Library::open(&legacy);
        old.insert(entry("aaaaaaaaaaa", 4, 1)).unwrap();
        old.flush().unwrap();
        fs::create_dir_all(target.join("audio")).unwrap();
        fs::write(target.join("audio/bbbbbbbbbbb.webm"), b"bbbb").unwrap();
        let mut new = Library::open(&target);
        new.insert(entry("bbbbbbbbbbb", 4, 2)).unwrap();
        new.flush().unwrap();
        drop(old);
        drop(new);

        assert!(stage_library_copy(&legacy, &target).unwrap());
        let merged = Library::open(&target);
        assert!(merged.get("aaaaaaaaaaa").is_some());
        assert!(merged.get("bbbbbbbbbbb").is_some());
        assert!(target.join("audio/aaaaaaaaaaa.webm").exists());
        assert!(target.join("audio/bbbbbbbbbbb.webm").exists());
    }

    #[test]
    fn migration_rejects_same_size_different_content() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        for (root, bytes, at) in [
            (&legacy, b"aaaa".as_slice(), 1),
            (&target, b"bbbb".as_slice(), 2),
        ] {
            fs::create_dir_all(root.join("audio")).unwrap();
            fs::write(root.join("audio/aaaaaaaaaaa.webm"), bytes).unwrap();
            let mut lib = Library::open(root);
            lib.insert(entry("aaaaaaaaaaa", 4, at)).unwrap();
            lib.flush().unwrap();
        }
        assert!(!migration_complete(&legacy, &target));
        assert!(stage_library_copy(&legacy, &target).unwrap());
        assert_eq!(
            fs::read(target.join("audio/aaaaaaaaaaa.webm")).unwrap(),
            b"aaaa"
        );
    }

    #[test]
    fn library_dir_migrates_once_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        fs::create_dir_all(legacy.join("audio")).unwrap();
        fs::write(legacy.join("index.json"), b"{}").unwrap();
        fs::write(legacy.join("audio/aaaaaaaaaaa.webm"), b"x").unwrap();
        assert!(!migration_complete(&legacy, &target));
        assert!(migrate_library_dir(&legacy, &target).unwrap());
        assert!(target.join("audio/aaaaaaaaaaa.webm").exists());
        assert!(!legacy.exists());
        assert!(!migrate_library_dir(&legacy, &target).unwrap());
    }

    #[test]
    fn library_dir_resumes_partial_copy_and_keeps_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        fs::create_dir_all(legacy.join("audio")).unwrap();
        fs::create_dir_all(legacy.join("covers")).unwrap();
        fs::create_dir_all(legacy.join("lyrics")).unwrap();
        fs::write(legacy.join("index.json"), b"{}").unwrap();
        fs::write(legacy.join("audio/aaaaaaaaaaa.webm"), b"a").unwrap();
        fs::write(legacy.join("audio/bbbbbbbbbbb.webm"), b"b").unwrap();
        fs::write(legacy.join("covers/aaaaaaaaaaa.jpg"), b"img").unwrap();
        fs::write(legacy.join("lyrics/aaaaaaaaaaa.json"), b"{}").unwrap();
        // Cópia interrompida: destino existe sem marcador e sem o segundo áudio.
        fs::create_dir_all(target.join("audio")).unwrap();
        fs::write(target.join("index.json"), b"{}").unwrap();
        // Arquivo truncado no destino: a retomada precisa recopiá-lo.
        fs::write(target.join("audio/aaaaaaaaaaa.webm"), b"xx").unwrap();
        assert!(!migration_complete(&legacy, &target));
        assert!(migrate_library_dir(&legacy, &target).unwrap());
        assert_eq!(
            fs::read(target.join("audio/aaaaaaaaaaa.webm")).unwrap(),
            b"a"
        );
        assert!(target.join("audio/bbbbbbbbbbb.webm").exists());
        assert!(target.join("covers/aaaaaaaaaaa.jpg").exists());
        assert!(target.join("lyrics/aaaaaaaaaaa.json").exists());
        assert!(!legacy.exists());
    }

    #[test]
    fn library_dir_empty_target_is_not_marked_complete() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("roaming/downloads");
        let target = dir.path().join("local/downloads");
        fs::create_dir_all(legacy.join("audio")).unwrap();
        fs::write(legacy.join("index.json"), b"{}").unwrap();
        fs::write(legacy.join("audio/aaaaaaaaaaa.webm"), b"x").unwrap();
        fs::create_dir_all(&target).unwrap();
        assert!(!migration_complete(&legacy, &target));
        // Sem marcador e com destino vazio: o legado é migrado, não ignorado.
        assert!(migrate_library_dir(&legacy, &target).unwrap());
        assert!(target.join("audio/aaaaaaaaaaa.webm").exists());
        assert!(!legacy.exists());
    }

    #[test]
    fn slices_are_read_and_closed() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.webm");
        fs::write(&p, b"0123456789").unwrap();
        assert_eq!(read_slice(&p, 2, 5).unwrap(), b"2345");
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn library_quota_deletes_files_and_keeps_protected() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path());
        fs::create_dir_all(lib.audio_dir()).unwrap();
        for (id, at) in [("aaaaaaaaaaa", 1), ("bbbbbbbbbbb", 2), ("ccccccccccc", 3)] {
            fs::write(lib.audio_path(id, "webm"), b"x").unwrap();
            lib.insert(entry(id, 10, at)).unwrap();
        }
        assert_eq!(lib.apply_quota(20, &["aaaaaaaaaaa"]), ["bbbbbbbbbbb"]);
        assert!(!lib.audio_path("bbbbbbbbbbb", "webm").exists());
        assert!(lib.audio_file("aaaaaaaaaaa").is_some());
        assert_eq!(lib.total_bytes(), 20);
        lib.clear();
        assert_eq!(lib.public_tracks().len(), 0);
        assert!(!lib.audio_path("aaaaaaaaaaa", "webm").exists());
        assert!(lib.wipe() && !dir.path().join("index.json").exists());
    }

    #[test]
    fn unreadable_library_blocks_save_and_rolls_back_insert() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("audio")).unwrap();
        fs::write(root.join("audio/aaaaaaaaaaa.webm"), b"x").unwrap();
        // index.json como diretório força erro de leitura e escrita.
        fs::create_dir(root.join("index.json")).unwrap();
        let mut lib = Library::open(root);
        assert!(lib.insert(entry("bbbbbbbbbbb", 1, 1)).is_err());
        assert!(lib.get("bbbbbbbbbbb").is_none());
        assert!(root.join("audio/aaaaaaaaaaa.webm").exists());
    }

    #[test]
    fn batch_insert_writes_index_only_on_flush() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path());
        for i in 0..50 {
            let id = format!("{i:011}");
            lib.insert(entry(&id, 1, i)).unwrap();
            assert!(lib.is_dirty());
        }
        assert!(!dir.path().join("index.json").exists());
        assert_eq!(lib.write_count(), 0);
        lib.flush().unwrap();
        assert!(!lib.is_dirty());
        assert_eq!(lib.write_count(), 1);
        let raw: IndexFile =
            serde_json::from_slice(&fs::read(dir.path().join("index.json")).unwrap()).unwrap();
        assert_eq!(raw.tracks.len(), 50);
        lib.flush().unwrap();
        assert_eq!(lib.write_count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn clear_keeps_tracks_whose_file_is_locked() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("downloads");
        let mut lib = Library::open(&root);
        fs::create_dir_all(lib.audio_dir()).unwrap();
        for id in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
            fs::write(lib.audio_path(id, "webm"), b"x").unwrap();
            lib.insert(entry(id, 1, 5)).unwrap();
        }
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(lib.audio_path("aaaaaaaaaaa", "webm"))
            .unwrap();
        lib.clear();
        assert!(lib.get("aaaaaaaaaaa").is_some());
        assert!(lib.get("bbbbbbbbbbb").is_none());
        drop(locked);
        lib.clear();
        assert!(lib.public_tracks().is_empty());
        assert!(!lib.audio_path("aaaaaaaaaaa", "webm").exists());
    }

    #[test]
    fn clear_deletes_files_of_ids_that_differ_only_in_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(&dir.path().join("downloads"));
        fs::create_dir_all(lib.audio_dir()).unwrap();
        fs::write(lib.audio_path("abcdefghijk", "webm"), b"x").unwrap();
        lib.insert(entry("abcdefghijk", 1, 5)).unwrap();
        lib.insert(entry("AbCdEfGhIjK", 1, 6)).unwrap();
        lib.clear();
        assert!(lib.public_tracks().is_empty());
        assert!(!lib.audio_path("abcdefghijk", "webm").exists());
    }

    #[test]
    fn flush_failure_keeps_entries_dirty_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path());
        fs::create_dir(dir.path().join("index.json")).unwrap();
        lib.insert(entry("aaaaaaaaaaa", 1, 1)).unwrap();
        assert!(lib.flush().is_err());
        assert!(lib.is_dirty());
        assert!(lib.get("aaaaaaaaaaa").is_some());
    }

    fn spawn_audio_server(
        body: Vec<u8>,
        abort_first: bool,
        ignore_range: bool,
        requests: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let Ok(mut stream) = stream else { break };
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
                let mut buf = [0u8; 8192];
                let read = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..read]).to_ascii_lowercase();
                let start = head
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.split('-').next())
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                requests.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let slice = &body[start.min(body.len())..];
                let status = if start == 0 || ignore_range {
                    "200 OK"
                } else {
                    "206 Partial Content"
                };
                let payload = if ignore_range && start > 0 {
                    body.as_slice()
                } else {
                    slice
                };
                // 206 real sempre traz `Content-Range`; o cliente confere o início.
                let content_range = if status.starts_with("206") {
                    format!(
                        "Content-Range: bytes {start}-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    String::new()
                };
                let mut response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: audio/webm\r\nContent-Length: {}\r\n{content_range}Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    payload.len()
                )
                .into_bytes();
                if abort_first && n == 0 && payload.len() > 32_768 {
                    let half = payload.len() / 2;
                    response.extend_from_slice(&payload[..half]);
                    let _ = stream.write_all(&response);
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                response.extend_from_slice(payload);
                let _ = stream.write_all(&response);
                let _ = stream.flush();
                // Fecha só depois do cliente (EOF ou timeout de leitura). Fechar
                // logo após o `write_all` deixa filtros HTTP de antivírus no
                // Windows (ESET/Norton) segurarem o fim da resposta no loopback
                // e derrubarem a conexão com RST ~19 s depois, o que força uma
                // segunda requisição e quebra a contagem dos testes.
                let mut sink = [0u8; 1024];
                while matches!(stream.read(&mut sink), Ok(len) if len > 0) {}
                if n >= 3 {
                    break;
                }
            }
        });
        format!("http://{addr}/audio")
    }

    /// Cliente para os testes que cortam a primeira resposta no meio. Com o
    /// filtro HTTP de antivírus no Windows, o corte não chega como erro: o
    /// filtro segura o fim da resposta e só derruba a conexão ~19 s depois.
    /// O `read_timeout` transforma essa espera em erro rápido de leitura, e o
    /// cliente retoma como faria após o corte.
    fn client_for_cut_connection() -> reqwest::Client {
        reqwest::Client::builder()
            .read_timeout(std::time::Duration::from_millis(500))
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn download_streams_in_a_single_request() {
        let mut body = vec![0u8; 3 * 1024 * 1024];
        body[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
        let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let url = spawn_audio_server(body.clone(), false, false, requests.clone());
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("a.part");
        let http = reqwest::Client::new();
        let cancel = AtomicBool::new(false);
        let mut seen = 0u64;
        let bytes = stream_audio(&http, &url, body.len() as u64, &part, &cancel, |n| seen = n)
            .await
            .unwrap();
        assert_eq!(bytes, body.len() as u64);
        assert_eq!(seen, body.len() as u64);
        assert_eq!(requests.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(fs::read(&part).unwrap(), body);
    }

    #[tokio::test]
    async fn download_recovers_when_server_ignores_range() {
        let mut body = vec![9u8; 300_000];
        body[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
        let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let url = spawn_audio_server(body.clone(), true, true, requests.clone());
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("c.part");
        let http = client_for_cut_connection();
        let cancel = AtomicBool::new(false);
        let bytes = stream_audio(&http, &url, body.len() as u64, &part, &cancel, |_| {})
            .await
            .unwrap();
        assert_eq!(bytes, body.len() as u64);
        // Sem `seek(Start(0))` após truncar, o arquivo teria prefixo de zeros.
        assert_eq!(fs::read(&part).unwrap(), body);
        assert!(requests.load(std::sync::atomic::Ordering::Relaxed) >= 2);
    }

    #[tokio::test]
    async fn download_resumes_from_offset_after_connection_cut() {
        let mut body = vec![7u8; 300_000];
        body[..4].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3]);
        let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let url = spawn_audio_server(body.clone(), true, false, requests.clone());
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("b.part");
        let http = client_for_cut_connection();
        let cancel = AtomicBool::new(false);
        let bytes = stream_audio(&http, &url, body.len() as u64, &part, &cancel, |_| {})
            .await
            .unwrap();
        assert_eq!(bytes, body.len() as u64);
        assert_eq!(fs::read(&part).unwrap(), body);
        assert!(requests.load(std::sync::atomic::Ordering::Relaxed) >= 2);
    }

    #[test]
    fn header_probe_handles_fragmented_chunks() {
        let mut probe = Vec::new();
        assert_eq!(probe_audio_header(&mut probe, &[0x1a, 0x45]), None);
        assert_eq!(probe_audio_header(&mut probe, &[0xdf, 0xa3, 0, 0]), None);
        assert_eq!(
            probe_audio_header(&mut probe, &[0, 0, 0, 0, 0, 0, 1, 2]),
            Some(true)
        );

        let mut bad = Vec::new();
        assert_eq!(probe_audio_header(&mut bad, b"<html>"), None);
        assert_eq!(probe_audio_header(&mut bad, b"<body!"), Some(false));
    }
}
