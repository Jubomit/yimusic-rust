use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use yimusic_types::{
    AddOutcome, AppError, ArtistData, ExistingTrack, HomeData, LibraryData, LyricsData,
    PlaylistData, RelatedData, Track, PLAYLIST_PENDING_TTL_MS,
};

use crate::innertube::playlist_utils::{
    added_video_from_response, all_set_ids, build_move_before, build_remove, copies_to_remove,
    find_duplicate, find_new_set, find_set, set_video_id_from_add_response, AddedVideo, Duplicate,
    EditResult,
};
use crate::innertube::{account, edit, next, pages, Client, InnertubeError};
use crate::lyrics::{plain_lines, LrclibError};
use crate::service::Ytm;

const MEMBERS_TTL: Duration = Duration::from_secs(60);
const MEMBERS_MAX: usize = 20;
const ADDED_TTL: Duration = Duration::from_millis(PLAYLIST_PENDING_TTL_MS);
const REMOVED_TTL: Duration = Duration::from_secs(120);
const LYRICS_CACHE_MAX: usize = 200;

pub fn user_playlist_id(id: &str) -> Option<String> {
    let pid = id.strip_prefix("VL").unwrap_or(id);
    (pid.starts_with("PL")
        && (4..=64).contains(&pid.len())
        && pid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then(|| pid.to_owned())
}

fn add_action(video_id: &str, force: bool) -> serde_json::Value {
    let dedupe = if force {
        "DEDUPE_OPTION_SKIP"
    } else {
        "DEDUPE_OPTION_CHECK"
    };
    serde_json::json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": video_id, "dedupeOption": dedupe })
}

fn msg(code: &str, message: &str) -> AppError {
    AppError::new(code, message)
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn sanitize_input_track(raw: Option<&Track>, video_id: &str) -> Track {
    let fallback = || Track {
        id: video_id.to_owned(),
        ..Track::default()
    };
    let Some(raw) = raw.filter(|t| t.id == video_id) else {
        return fallback();
    };
    let Ok(value) = serde_json::to_value(raw) else {
        return fallback();
    };
    let Some(track) = crate::downloads::sanitize_track(&value) else {
        return fallback();
    };
    Track {
        id: track.id,
        title: track.title,
        artist: track.artist,
        artists: track.artists,
        kind: crate::service::clean_text(&raw.kind, 40),
        album: track.album,
        duration: track.duration as f64,
        cover: track.cover,
        color: track.color,
        secondary_color: track.secondary_color,
        ..Track::default()
    }
}

fn new_added_video(data: &serde_json::Value, before: Option<&PlaylistData>) -> Option<AddedVideo> {
    added_video_from_response(data).filter(|added| {
        before.is_none_or(|p| {
            !p.tracks
                .iter()
                .any(|t| t.set_video_ids.contains(&added.set_video_id))
        })
    })
}

/// SYN-13: só pula a leitura da playlist quando o `setVideoId` veio da UI e
/// existe cache **não vazio** de membros; cache vazio/expirado lê e valida.
fn needs_playlist_read(set_video_id: Option<&str>, cached_members: Option<&[Track]>) -> bool {
    set_video_id.is_none() || !cached_members.is_some_and(|members| !members.is_empty())
}

/// SYN-13: deduce `setVideoId -> addedAt` da própria leitura da playlist, sem
/// um segundo `browse` só para remover duplicatas.
fn added_map(tracks: &[Track]) -> HashMap<String, f64> {
    tracks
        .iter()
        .flat_map(|t| {
            let at = t.added_at.unwrap_or(0.0) / 1000.0;
            t.set_video_ids.iter().map(move |s| (s.clone(), at))
        })
        .collect()
}

fn duplicate_error(dup: &Duplicate) -> AppError {
    let (track, version) = match dup {
        Duplicate::Exact(t) => (t, false),
        Duplicate::Version(t) => (t, true),
    };
    let message = if version {
        let kind = match track.kind.as_str() {
            "video" => "videoclipe",
            "song" => "música",
            _ => "",
        };
        if track.title.is_empty() || kind.is_empty() {
            "Outra versão desta música já está nesta playlist.".to_owned()
        } else {
            format!(
                "A versão de {kind} desta faixa (\"{}\") já está nesta playlist.",
                track.title
            )
        }
    } else {
        "A faixa já está nesta playlist.".to_owned()
    };
    AppError {
        code: "duplicate".into(),
        message,
        duplicate: true,
        version,
        existing_title: track.title.clone(),
        existing_track: Some(Box::new(ExistingTrack {
            set_video_id: track.set_video_ids.last().cloned().unwrap_or_default(),
            video_id: track.id.clone(),
            cover: track.cover.clone(),
        })),
        ..AppError::default()
    }
}

impl Ytm {
    fn personal_client(&self) -> Result<Arc<Client>, InnertubeError> {
        if !self.has_cookie() {
            return Err(InnertubeError::NeedsCookie);
        }
        self.client()
    }

    async fn to_app_error(&self, e: InnertubeError) -> AppError {
        if matches!(e, InnertubeError::GuestLibrary) {
            if let Ok(c) = self.client() {
                if matches!(account::fetch(&c).await, Ok(None)) {
                    return e.into();
                }
            }
            return InnertubeError::Parse.into();
        }
        tracing::warn!("YTM: {e}");
        e.into()
    }

    fn hidden(&self, pid: &str) -> HashSet<String> {
        let mut inner = self.lock();
        let Some(map) = inner.removed.get_mut(pid) else {
            return HashSet::new();
        };
        map.retain(|_, at| at.elapsed() <= REMOVED_TTL);
        map.keys().cloned().collect()
    }

    fn mark_removed(&self, pid: &str, set_ids: &[String]) {
        let mut inner = self.lock();
        if let Some(pending) = inner.added.get_mut(pid) {
            pending
                .retain(|(track, _)| !track.set_video_ids.iter().any(|set| set_ids.contains(set)));
        }
        if inner.added.get(pid).is_some_and(Vec::is_empty) {
            inner.added.remove(pid);
        }
        let map = inner.removed.entry(pid.to_owned()).or_default();
        map.retain(|_, at| at.elapsed() <= REMOVED_TTL);
        for s in set_ids {
            map.insert(s.clone(), Instant::now());
        }
    }

    fn forget_members(&self, pid: &str) {
        self.lock().members.retain(|(p, _, _)| p != pid);
        self.invalidate_playlist_page(pid);
    }

    fn cached_members(&self, pid: &str) -> Option<Vec<Track>> {
        let inner = self.lock();
        inner
            .members
            .iter()
            .find(|(p, at, _)| p == pid && at.elapsed() < MEMBERS_TTL)
            .map(|(_, _, tracks)| tracks.clone())
    }

    fn remember_members(&self, pid: &str, tracks: &[Track]) {
        let mut inner = self.lock();
        inner.members.retain(|(p, _, _)| p != pid);
        inner
            .members
            .push_back((pid.to_owned(), Instant::now(), tracks.to_vec()));
        while inner.members.len() > MEMBERS_MAX {
            inner.members.pop_front();
        }
    }

    fn remember_added(
        &self,
        pid: &str,
        requested_video_id: &str,
        added: &AddedVideo,
        mut track: Track,
    ) -> AddOutcome {
        track.id = added.video_id.clone();
        track.set_video_ids = vec![added.set_video_id.clone()];
        track.copies = Some(1);
        track.added_at = Some(now_ms());
        self.forget_members(pid);
        {
            let mut inner = self.lock();
            inner.added.retain(|_, entries| {
                entries.retain(|(_, at)| at.elapsed() <= ADDED_TTL);
                !entries.is_empty()
            });
            let entries = inner.added.entry(pid.to_owned()).or_default();
            if let Some((current, at)) = entries
                .iter_mut()
                .find(|(t, _)| t.set_video_ids.iter().any(|s| s == &added.set_video_id))
            {
                *current = track.clone();
                *at = Instant::now();
            } else {
                entries.push((track.clone(), Instant::now()));
            }
        }
        let listed_as =
            (track.id != requested_video_id && !track.title.is_empty()).then(|| track.clone());
        AddOutcome {
            set_video_id: added.set_video_id.clone(),
            listed_video_id: track.id.clone(),
            listed_as,
        }
    }

    fn apply_pending_added(&self, pid: &str, tracks: &mut Vec<Track>, include_blank: bool) -> u32 {
        let mut inner = self.lock();
        let Some(pending) = inner.added.get_mut(pid) else {
            return 0;
        };
        pending.retain(|(_, at)| at.elapsed() <= ADDED_TTL);
        let mut copies: u32 = 0;
        let mut index = 0;
        while index < pending.len() {
            let (track, _) = pending[index].clone();
            let Some(set) = track.set_video_ids.first().cloned() else {
                pending.remove(index);
                continue;
            };
            if tracks
                .iter()
                .any(|t| t.set_video_ids.iter().any(|s| s == &set))
            {
                pending.remove(index);
                continue;
            }
            if track.title.is_empty() && !include_blank {
                index += 1;
                continue;
            }
            if let Some(existing) = tracks.iter_mut().find(|t| t.id == track.id) {
                existing.set_video_ids.push(set);
                existing.copies = Some(existing.copies.unwrap_or(1).saturating_add(1));
                copies = copies.saturating_add(1);
            } else {
                tracks.push(track);
            }
            index += 1;
        }
        if pending.is_empty() {
            inner.added.remove(pid);
        }
        copies
    }

    pub fn with_pending_added(&self, mut data: PlaylistData) -> PlaylistData {
        let pid = data.id.clone();
        let copies = self.apply_pending_added(&pid, &mut data.tracks, false);
        data.duplicates = data.duplicates.saturating_add(copies);
        data
    }

    async fn lock_playlist(&self, pid: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let m = {
            let mut locks = self
                .playlist_locks
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            Arc::clone(locks.entry(pid.to_owned()).or_default())
        };
        m.lock_owned().await
    }

    async fn read_playlist(
        &self,
        client: &Client,
        pid: &str,
    ) -> Result<PlaylistData, InnertubeError> {
        let data = self.cached_playlist(client, pid, &self.hidden(pid)).await?;
        if pid.starts_with("PL") {
            self.remember_members(pid, &data.tracks);
        }
        Ok(data)
    }

    async fn known_members(
        &self,
        client: &Client,
        pid: &str,
        fresh: bool,
    ) -> Result<Vec<Track>, InnertubeError> {
        if !fresh {
            let inner = self.lock();
            if let Some((_, at, tracks)) = inner.members.iter().find(|(p, _, _)| p == pid) {
                if at.elapsed() < MEMBERS_TTL {
                    return Ok(tracks.clone());
                }
            }
        }
        Ok(self.read_playlist(client, pid).await?.tracks)
    }

    async fn existing_copy(
        &self,
        client: &Client,
        pid: &str,
        video_id: &str,
        fresh: bool,
    ) -> Option<AppError> {
        let mut tracks = match self.known_members(client, pid, fresh).await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("leitura da playlist para checar duplicata falhou: {e}");
                return None;
            }
        };
        self.apply_pending_added(pid, &mut tracks, true);
        if let Some(d) = find_duplicate(&tracks, video_id, &[]) {
            return Some(duplicate_error(&d));
        }
        let versions = next::version_ids_of(client, video_id).await;
        find_duplicate(&tracks, video_id, &versions).map(|d| duplicate_error(&d))
    }

    pub async fn home(&self) -> Result<HomeData, AppError> {
        self.home_with(|_| {}).await
    }

    /// `first` recebe a primeira página assim que chega, quando não há cache.
    pub async fn home_with(
        &self,
        first: impl FnOnce(HomeData) + Send,
    ) -> Result<HomeData, AppError> {
        match self.cached_home(first).await {
            Ok(h) => Ok(h),
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn library(&self) -> Result<LibraryData, AppError> {
        if !self.has_cookie() {
            return Err(AppError::from(InnertubeError::NeedsCookie));
        }
        match self.cached_library().await {
            Ok(l) => {
                self.record_playlist_count(
                    l.playlists
                        .iter()
                        .filter(|p| p.id != "LM" && p.id != "SE")
                        .count() as u32,
                );
                Ok(l)
            }
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn liked(&self) -> Result<PlaylistData, AppError> {
        let c = self.personal_client().map_err(AppError::from)?;
        match self.read_playlist(&c, "LM").await {
            Ok(p) => {
                self.record_likes_count(p.tracks.len() as u32);
                Ok(p)
            }
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn playlist(&self, id: &str) -> Result<PlaylistData, AppError> {
        let pid = pages::valid_playlist_id(id).ok_or_else(AppError::invalid)?;
        let c = self.client().map_err(AppError::from)?;
        match self.read_playlist(&c, &pid).await {
            Ok(p) => Ok(p),
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn album(&self, browse_id: &str) -> Result<PlaylistData, AppError> {
        let c = self.client().map_err(AppError::from)?;
        match pages::album(&c, browse_id).await {
            Ok(p) => Ok(p),
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn artist(&self, channel_id: &str) -> Result<ArtistData, AppError> {
        let c = self.client().map_err(AppError::from)?;
        match pages::artist(&c, channel_id).await {
            Ok(a) => Ok(a),
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn related(&self, video_id: &str) -> Result<RelatedData, AppError> {
        let c = self.client().map_err(AppError::from)?;
        match next::related(&c, video_id).await {
            Ok(r) => Ok(r),
            Err(e) => Err(self.to_app_error(e).await),
        }
    }

    pub async fn like(&self, video_id: &str, like: bool) -> Result<(), AppError> {
        let c = self.personal_client().map_err(AppError::from)?;
        edit::set_like(&c, video_id, like)
            .await
            .map_err(AppError::from)?;
        self.invalidate_playlist_page("LM");
        Ok(())
    }

    async fn listed_track(
        &self,
        c: &Client,
        requested_video_id: &str,
        input: Option<&Track>,
        before: Option<&PlaylistData>,
        added: &AddedVideo,
    ) -> Track {
        let input = sanitize_input_track(input, requested_video_id);
        let mut track = before
            .and_then(|p| p.tracks.iter().find(|t| t.id == added.video_id).cloned())
            .unwrap_or_else(|| {
                if added.video_id == requested_video_id {
                    input
                } else {
                    Track::default()
                }
            });
        if track.id.is_empty() && added.video_id != requested_video_id {
            if let Some(found) = next::track_from_link(c, &added.video_id).await {
                track = found;
            }
        }
        if track.id.is_empty() {
            track.id = added.video_id.clone();
        }
        track
    }

    async fn confirm_added(
        &self,
        c: &Client,
        pid: &str,
        video_id: &str,
        before: Option<&PlaylistData>,
        expected: Option<&AddedVideo>,
    ) -> Option<(AddedVideo, Track)> {
        if expected.is_none() && before.is_none_or(|p| !p.complete) {
            return None;
        }
        let before_sets = before.map(|p| all_set_ids(&p.tracks)).unwrap_or_default();
        let versions = if expected.is_some() {
            Vec::new()
        } else {
            next::version_ids_of(c, video_id).await
        };
        for attempt in 0..6 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let fresh = match pages::playlist(c, pid, &HashSet::new()).await {
                Ok(data) => data,
                Err(e) => {
                    tracing::warn!("leitura para confirmar adição falhou: {e}");
                    continue;
                }
            };
            if expected.is_none() && !fresh.complete {
                return None;
            }
            let found = match expected {
                Some(expected) => find_set(&fresh.tracks, &expected.set_video_id),
                None => find_new_set(&fresh.tracks, video_id, &versions, &before_sets),
            };
            if let Some((track, set_video_id)) = found {
                let added = AddedVideo {
                    set_video_id: set_video_id.clone(),
                    video_id: track.id.clone(),
                };
                let mut listed = track.clone();
                listed.set_video_ids = vec![set_video_id];
                listed.copies = Some(1);
                listed.added_at = Some(now_ms());
                return Some((added, listed));
            }
        }
        None
    }

    pub async fn playlist_add(
        &self,
        playlist_id: &str,
        video_id: &str,
        track: Option<&Track>,
        force: bool,
    ) -> Result<AddOutcome, AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        if !force {
            if let Some(dup) = self.existing_copy(&c, &pid, video_id, false).await {
                self.forget_members(&pid);
                return Err(dup);
            }
        }
        let before = match pages::playlist(&c, &pid, &HashSet::new()).await {
            Ok(data) => Some(data),
            Err(e) => {
                tracing::warn!("leitura anterior à adição falhou: {e}");
                None
            }
        };
        let action = add_action(video_id, force);
        let (result, data) = edit::edit_playlist(&c, &pid, vec![action])
            .await
            .map_err(AppError::from)?;
        if result == EditResult::Ok {
            if let Some(added) = new_added_video(&data, before.as_ref()) {
                if let Some((confirmed, listed)) = self
                    .confirm_added(&c, &pid, video_id, before.as_ref(), Some(&added))
                    .await
                {
                    return Ok(self.remember_added(&pid, video_id, &confirmed, listed));
                }
                let listed = self
                    .listed_track(&c, video_id, track, before.as_ref(), &added)
                    .await;
                return Ok(self.remember_added(&pid, video_id, &added, listed));
            }
            if let Some((added, listed)) = self
                .confirm_added(&c, &pid, video_id, before.as_ref(), None)
                .await
            {
                return Ok(self.remember_added(&pid, video_id, &added, listed));
            }
            self.forget_members(&pid);
            let message = if before.as_ref().is_some_and(|p| !p.complete) {
                "A leitura da playlist é parcial; a adição pode ter sido concluída. Recarregue antes de tentar de novo."
            } else {
                "O YouTube aceitou o pedido, mas não foi possível confirmar a adição. Recarregue a playlist antes de tentar de novo."
            };
            return Err(msg("unconfirmed", message));
        }
        self.forget_members(&pid);
        if !force {
            if let Some(dup) = self.existing_copy(&c, &pid, video_id, true).await {
                return Err(dup);
            }
        }
        Err(msg("error", "Não foi possível adicionar à playlist."))
    }

    pub async fn playlist_remove(
        &self,
        playlist_id: &str,
        video_id: &str,
        set_video_id: Option<&str>,
    ) -> Result<String, AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        // SYN-13: a UI envia o setVideoId da faixa; só lê a playlist quando
        // ele não veio (ou quando é preciso validar `editable`).
        let target = match set_video_id {
            Some(set) => set.to_owned(),
            None => {
                let pl = self.read_playlist(&c, &pid).await.map_err(AppError::from)?;
                if !pl.editable {
                    return Err(msg(
                        "error",
                        "Só dá para remover faixas das suas playlists.",
                    ));
                }
                pl.tracks
                    .iter()
                    .find(|t| t.id == video_id)
                    .and_then(|t| t.set_video_ids.last().cloned())
                    .ok_or_else(|| msg("error", "A faixa já não está nesta playlist."))?
            }
        };
        self.forget_members(&pid);
        let (result, _) = edit::edit_playlist(&c, &pid, vec![build_remove(&target, video_id)])
            .await
            .map_err(AppError::from)?;
        if result != EditResult::Ok {
            return Err(msg("error", "Não foi possível remover da playlist."));
        }
        self.mark_removed(&pid, std::slice::from_ref(&target));
        Ok(target)
    }

    pub async fn playlist_replace(
        &self,
        playlist_id: &str,
        old_video_id: &str,
        old_set_video_id: Option<&str>,
        new_video_id: &str,
        force: bool,
    ) -> Result<(String, String), AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        if old_video_id == new_video_id {
            return Err(msg("invalid", "Escolha uma música diferente da atual."));
        }
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        let cached = self.cached_members(&pid);
        // SYN-13: com `oldSetVideoId` da UI só pulamos a leitura inteira se o
        // cache de membros ainda estiver fresco; sem cache, lemos para validar
        // `editable`/duplicata em vez de confiar cegamente no id.
        let need_read = needs_playlist_read(old_set_video_id, cached.as_deref());
        let pl = if need_read {
            let pl = self.read_playlist(&c, &pid).await.map_err(AppError::from)?;
            if !pl.editable {
                return Err(msg(
                    "error",
                    "Só dá para substituir faixas das suas playlists.",
                ));
            }
            Some(pl)
        } else {
            None
        };
        let known: Option<&[Track]> = pl
            .as_ref()
            .map(|p| p.tracks.as_slice())
            .or(cached.as_deref());
        let old_set = match old_set_video_id {
            Some(set) => set.to_owned(),
            None => known
                .and_then(|tracks| tracks.iter().find(|t| t.id == old_video_id))
                .and_then(|t| t.set_video_ids.last().cloned())
                .ok_or_else(|| msg("error", "A faixa já não está nesta playlist."))?,
        };
        if !force {
            if let Some(d) = known.and_then(|tracks| find_duplicate(tracks, new_video_id, &[])) {
                return Err(duplicate_error(&d));
            }
            let versions = next::version_ids_of(&c, new_video_id).await;
            if let Some(d) =
                known.and_then(|tracks| find_duplicate(tracks, new_video_id, &versions))
            {
                return Err(duplicate_error(&d));
            }
        }
        let before = known.map(all_set_ids).unwrap_or_default();
        self.forget_members(&pid);
        let add = add_action(new_video_id, force);
        let (result, data) = edit::edit_playlist(&c, &pid, vec![add])
            .await
            .map_err(AppError::from)?;
        if result != EditResult::Ok {
            if !force {
                if let Some(dup) = self.existing_copy(&c, &pid, new_video_id, true).await {
                    return Err(dup);
                }
            }
            return Err(msg(
                "error",
                "Não foi possível adicionar a nova música à playlist.",
            ));
        }
        let mut new_set = set_video_id_from_add_response(&data, new_video_id);
        for i in 0..6 {
            if new_set.is_some() {
                break;
            }
            if i > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let fresh = pages::playlist(&c, &pid, &HashSet::new())
                .await
                .map_err(AppError::from)?;
            new_set = find_new_set(&fresh.tracks, new_video_id, &[], &before).map(|(_, set)| set);
        }
        let new_set = new_set.ok_or_else(|| {
            msg("error", "A nova música entrou na playlist, mas não deu para posicioná-la. Remova-a à mão se sobrar.")
        })?;
        let moved =
            edit::edit_playlist(&c, &pid, vec![build_move_before(&new_set, &old_set)]).await;
        if !matches!(moved, Ok((EditResult::Ok, _))) {
            return Err(self.undo_add(&c, &pid, &new_set, new_video_id).await);
        }
        let removed =
            edit::edit_playlist(&c, &pid, vec![build_remove(&old_set, old_video_id)]).await;
        if !matches!(removed, Ok((EditResult::Ok, _))) {
            return Err(self.undo_add(&c, &pid, &new_set, new_video_id).await);
        }
        self.mark_removed(&pid, std::slice::from_ref(&old_set));
        self.forget_members(&pid);
        Ok((old_set, new_set))
    }

    async fn undo_add(&self, c: &Client, pid: &str, new_set: &str, new_video_id: &str) -> AppError {
        let undone = edit::edit_playlist(c, pid, vec![build_remove(new_set, new_video_id)]).await;
        if matches!(undone, Ok((EditResult::Ok, _))) {
            self.mark_removed(pid, &[new_set.to_owned()]);
        }
        msg("error", "Não foi possível substituir a música.")
    }

    pub async fn playlist_dedupe(&self, playlist_id: &str) -> Result<usize, AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        let pl = self.read_playlist(&c, &pid).await.map_err(AppError::from)?;
        if !pl.editable {
            return Err(msg("error", "Só dá para editar as suas playlists."));
        }
        let added: HashMap<String, f64> = added_map(&pl.tracks);
        let actions: Vec<serde_json::Value> = pl
            .tracks
            .iter()
            .filter(|t| t.set_video_ids.len() > 1)
            .flat_map(|t| {
                copies_to_remove(&t.set_video_ids, &added)
                    .into_iter()
                    .map(move |s| (s, t.id.clone()))
            })
            .map(|(s, id)| build_remove(&s, &id))
            .collect();
        if actions.is_empty() {
            return Ok(0);
        }
        let set_ids: Vec<String> = actions
            .iter()
            .filter_map(|a| a["setVideoId"].as_str().map(str::to_owned))
            .collect();
        self.forget_members(&pid);
        let (result, _) = edit::edit_playlist(&c, &pid, actions)
            .await
            .map_err(AppError::from)?;
        if result != EditResult::Ok {
            return Err(msg("error", "Não foi possível remover as repetidas."));
        }
        self.mark_removed(&pid, &set_ids);
        Ok(set_ids.len())
    }

    pub async fn playlist_update(
        &self,
        playlist_id: &str,
        title: Option<&str>,
        description: Option<&str>,
    ) -> Result<(), AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let mut actions = Vec::new();
        if let Some(t) = title {
            let name = crate::service::clean_text(t, 150);
            if name.is_empty() {
                return Err(msg("invalid", "Dê um nome à playlist."));
            }
            actions.push(
                serde_json::json!({ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name }),
            );
        }
        if let Some(d) = description {
            actions.push(serde_json::json!({ "action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": d.trim().chars().take(1000).collect::<String>() }));
        }
        if actions.is_empty() {
            return Err(msg("invalid", "Nada para atualizar."));
        }
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        let (result, _) = edit::edit_playlist(&c, &pid, actions)
            .await
            .map_err(AppError::from)?;
        if result != EditResult::Ok {
            return Err(msg("error", "Não foi possível atualizar a playlist."));
        }
        self.invalidate_playlist_page(&pid);
        Ok(())
    }

    pub async fn playlist_delete(&self, playlist_id: &str) -> Result<(), AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        let r = edit::delete_playlist(&c, &pid).await;
        self.forget_members(&pid);
        self.invalidate_library_page();
        r.map_err(|_| msg("error", "Não foi possível apagar a playlist."))
    }

    pub async fn playlist_create(
        &self,
        title: &str,
        video_ids: &[String],
    ) -> Result<String, AppError> {
        let name = crate::service::clean_text(title, 150);
        if name.is_empty() {
            return Err(msg("invalid", "Dê um nome à playlist."));
        }
        let mut ids: Vec<String> = Vec::new();
        for id in video_ids {
            if !crate::innertube::parse::is_video_id(id) {
                return Err(AppError::invalid());
            }
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        if ids.is_empty() || ids.len() > 200 {
            return Err(AppError::invalid());
        }
        let c = self.personal_client().map_err(AppError::from)?;
        let created = edit::create_playlist(&c, &name, &ids)
            .await
            .map_err(|_| msg("error", "Não foi possível criar a playlist."))?;
        self.invalidate_library_page();
        Ok(created)
    }

    pub async fn lyrics(
        &self,
        id: &str,
        title: &str,
        artist: &str,
        album: &str,
        duration: f64,
        external: bool,
    ) -> LyricsData {
        let valid_id = crate::innertube::parse::is_video_id(id);
        let key = format!("{id}|{}", u8::from(external));
        if valid_id {
            let mut inner = self.lock();
            if let Some(pos) = inner.lyrics_cache.iter().position(|(k, _)| *k == key) {
                let hit = inner.lyrics_cache.remove(pos).expect("posição válida");
                let data = hit.1.clone();
                inner.lyrics_cache.push_back(hit);
                return data;
            }
        }
        let mut lrclib_failed = false;
        let mut plain_from_lrclib = None;
        if external {
            // CORE-07: o prazo total fica dentro do `find`, que preserva a letra
            // simples já achada se a busca estourar.
            match self.lrclib.find(title, artist, album, duration).await {
                Ok(Some(d)) if d.synced => return self.remember_lyrics(valid_id, key, d, false),
                Ok(other) => plain_from_lrclib = other,
                Err(LrclibError::RateLimited) | Err(LrclibError::Other(_)) => lrclib_failed = true,
            }
        }
        if let Some(p) = plain_from_lrclib {
            return self.remember_lyrics(valid_id, key, p, lrclib_failed);
        }
        if valid_id {
            if let Ok(c) = self.client() {
                if let Ok(Some(text)) = next::youtube_lyrics(&c, id).await {
                    return self.remember_lyrics(
                        valid_id,
                        key,
                        LyricsData {
                            synced: false,
                            lines: plain_lines(&text),
                        },
                        lrclib_failed,
                    );
                }
            }
        }
        LyricsData::default()
    }

    fn remember_lyrics(
        &self,
        valid_id: bool,
        key: String,
        data: LyricsData,
        degraded: bool,
    ) -> LyricsData {
        if valid_id && !data.lines.is_empty() && !(degraded && !data.synced) {
            let mut inner = self.lock();
            inner.lyrics_cache.push_back((key, data.clone()));
            while inner.lyrics_cache.len() > LYRICS_CACHE_MAX {
                inner.lyrics_cache.pop_front();
            }
        }
        data
    }

    pub async fn cover_colors(&self, url: &str) -> Result<(String, String), AppError> {
        self.cover_colors_or(url, None, None).await
    }

    pub async fn cover_colors_or(
        &self,
        url: &str,
        color: Option<&str>,
        secondary_color: Option<&str>,
    ) -> Result<(String, String), AppError> {
        if let (Some(color), Some(secondary)) = (color, secondary_color) {
            if let Some(colors) = self.covers.known(url, color, secondary) {
                return Ok(colors);
            }
        }
        self.covers.colors(url).await.map_err(|e| match e {
            crate::cover::CoverError::InvalidUrl => AppError::invalid(),
            other => msg("error", &other.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_playlist_ids() {
        assert_eq!(user_playlist_id("VLPLabc").as_deref(), Some("PLabc"));
        assert_eq!(user_playlist_id("PLx_y-z").as_deref(), Some("PLx_y-z"));
        assert_eq!(user_playlist_id("LM"), None);
        assert_eq!(user_playlist_id("OLAK5uy_x"), None);
        assert_eq!(user_playlist_id("RDAMVMx"), None);
        assert_eq!(user_playlist_id("PL../x"), None);
    }

    #[test]
    fn force_add_skips_dedupe() {
        assert_eq!(add_action("x", true)["dedupeOption"], "DEDUPE_OPTION_SKIP");
        assert_eq!(
            add_action("x", false)["dedupeOption"],
            "DEDUPE_OPTION_CHECK"
        );
    }

    #[test]
    fn playlist_read_only_skipped_with_set_id_and_cache() {
        let one = [Track {
            id: "dQw4w9WgXcQ".into(),
            ..Track::default()
        }];
        assert!(needs_playlist_read(None, None));
        assert!(needs_playlist_read(None, Some(one.as_slice())));
        assert!(needs_playlist_read(Some("set"), None));
        assert!(needs_playlist_read(Some("set"), Some(&[])));
        assert!(!needs_playlist_read(Some("set"), Some(one.as_slice())));
    }

    #[test]
    fn added_map_reuses_playlist_read() {
        let tracks = vec![Track {
            id: "dQw4w9WgXcQ".into(),
            set_video_ids: vec!["a".into(), "b".into()],
            added_at: Some(1_700_000.0),
            ..Track::default()
        }];
        let map = added_map(&tracks);
        assert_eq!(map.get("a"), Some(&1700.0));
        assert_eq!(map.get("b"), Some(&1700.0));
    }

    #[test]
    fn duplicate_messages() {
        let t = Track {
            id: "dQw4w9WgXcQ".into(),
            title: "Bohemian Rhapsody".into(),
            kind: "song".into(),
            cover: "https://lh3.googleusercontent.com/cover".into(),
            set_video_ids: vec!["SET1".into()],
            ..Track::default()
        };
        let e = duplicate_error(&Duplicate::Version(&t));
        assert!(e.duplicate && e.version && e.message.contains("Bohemian Rhapsody"));
        assert!(e.message.contains("música"));
        let existing = e.existing_track.as_deref().unwrap();
        assert_eq!(existing.video_id, t.id);
        assert_eq!(existing.set_video_id, "SET1");
        assert_eq!(existing.cover, t.cover);
        let e = duplicate_error(&Duplicate::Exact(&t));
        assert!(e.duplicate && !e.version && e.message == "A faixa já está nesta playlist.");
    }

    #[test]
    fn add_response_cannot_echo_a_preexisting_set() {
        let response = |set: &str| {
            serde_json::json!({ "playlistEditResults": [
                { "playlistEditVideoAddedResultData": {
                    "videoId": "BSTsnWoslP4",
                    "setVideoId": set
                } }
            ]})
        };
        let before = PlaylistData {
            tracks: vec![Track {
                id: "BSTsnWoslP4".into(),
                set_video_ids: vec!["OLD".into()],
                ..Track::default()
            }],
            ..PlaylistData::default()
        };
        assert!(new_added_video(&response("OLD"), Some(&before)).is_none());
        assert_eq!(
            new_added_video(&response("NEW"), Some(&before))
                .map(|added| added.set_video_id)
                .as_deref(),
            Some("NEW")
        );
        // A resposta explícita prova a adição mesmo se a leitura anterior falhar.
        assert!(new_added_video(&response("OLD"), None).is_some());
    }

    #[test]
    fn input_track_is_sanitized_and_must_match_video_id() {
        let raw = Track {
            id: "dQw4w9WgXcQ".into(),
            title: "  Título\u{0}\n".into(),
            cover: "javascript:alert(1)".into(),
            ..Track::default()
        };
        let clean = sanitize_input_track(Some(&raw), "dQw4w9WgXcQ");
        assert_eq!(clean.title, "Título");
        assert!(clean.cover.is_empty());

        let mismatched = sanitize_input_track(Some(&raw), "BSTsnWoslP4");
        assert_eq!(mismatched.id, "BSTsnWoslP4");
        assert!(mismatched.title.is_empty());
    }

    #[test]
    fn outcome_reports_actual_listed_version() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET2".into(),
            video_id: "BSTsnWoslP4".into(),
        };
        let outcome = ytm.remember_added(
            "PL1",
            "fJ9rUzIMcZQ",
            &added,
            Track {
                id: added.video_id.clone(),
                title: "Versão listada".into(),
                ..Track::default()
            },
        );
        assert_eq!(outcome.listed_video_id, "BSTsnWoslP4");
        assert_eq!(
            outcome.listed_as.map(|track| track.title).as_deref(),
            Some("Versão listada")
        );
    }

    #[test]
    fn pending_add_is_presentational_and_leaves_after_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET1".into(),
            video_id: "dQw4w9WgXcQ".into(),
        };
        let track = Track {
            id: added.video_id.clone(),
            title: "Song".into(),
            ..Track::default()
        };
        let outcome = ytm.remember_added("PL1", &added.video_id, &added, track);
        assert_eq!(outcome.set_video_id, "SET1");
        assert!(outcome.listed_as.is_none());
        assert!(ytm.lock().members.is_empty());

        let raw = PlaylistData {
            id: "PL1".into(),
            complete: true,
            ..PlaylistData::default()
        };
        let shown = ytm.with_pending_added(raw.clone());
        assert_eq!(shown.tracks.len(), 1);
        assert_eq!(shown.tracks[0].set_video_ids, vec!["SET1"]);
        assert!(raw.tracks.is_empty());

        let confirmed = PlaylistData {
            tracks: vec![Track {
                id: added.video_id.clone(),
                title: "Song".into(),
                set_video_ids: vec!["SET1".into()],
                ..Track::default()
            }],
            ..raw.clone()
        };
        assert_eq!(ytm.with_pending_added(confirmed).tracks.len(), 1);
        assert!(ytm.with_pending_added(raw).tracks.is_empty());
    }

    #[test]
    fn blank_pending_is_only_used_for_duplicate_checks() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET1".into(),
            video_id: "dQw4w9WgXcQ".into(),
        };
        ytm.remember_added("PL1", &added.video_id, &added, Track::default());

        let mut presentation = Vec::new();
        ytm.apply_pending_added("PL1", &mut presentation, false);
        assert!(presentation.is_empty());

        let mut duplicates = Vec::new();
        ytm.apply_pending_added("PL1", &mut duplicates, true);
        assert_eq!(duplicates.len(), 1);
        assert_eq!(duplicates[0].id, added.video_id);
    }

    #[test]
    fn pending_add_expires() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET1".into(),
            video_id: "dQw4w9WgXcQ".into(),
        };
        ytm.remember_added(
            "PL1",
            &added.video_id,
            &added,
            Track {
                id: added.video_id.clone(),
                title: "Song".into(),
                ..Track::default()
            },
        );
        {
            let mut inner = ytm.lock();
            inner.added.get_mut("PL1").unwrap()[0].1 =
                Instant::now() - (ADDED_TTL + Duration::from_secs(1));
        }
        let shown = ytm.with_pending_added(PlaylistData {
            id: "PL1".into(),
            ..PlaylistData::default()
        });
        assert!(shown.tracks.is_empty());
        assert!(!ytm.lock().added.contains_key("PL1"));
    }

    #[test]
    fn removed_set_purges_pending_add() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET1".into(),
            video_id: "dQw4w9WgXcQ".into(),
        };
        ytm.remember_added(
            "PL1",
            &added.video_id,
            &added,
            Track {
                id: added.video_id.clone(),
                title: "Song".into(),
                ..Track::default()
            },
        );
        ytm.mark_removed("PL1", &["SET1".into()]);

        assert!(!ytm.lock().added.contains_key("PL1"));
        let shown = ytm.with_pending_added(PlaylistData {
            id: "PL1".into(),
            ..PlaylistData::default()
        });
        assert!(shown.tracks.is_empty());
    }

    #[test]
    fn pending_copy_merges_into_existing_video_group() {
        let dir = tempfile::tempdir().unwrap();
        let ytm = Ytm::open(dir.path(), None).unwrap();
        let added = AddedVideo {
            set_video_id: "SET2".into(),
            video_id: "dQw4w9WgXcQ".into(),
        };
        ytm.remember_added(
            "PL1",
            &added.video_id,
            &added,
            Track {
                id: added.video_id.clone(),
                title: "Song".into(),
                ..Track::default()
            },
        );
        let shown = ytm.with_pending_added(PlaylistData {
            id: "PL1".into(),
            tracks: vec![Track {
                id: added.video_id.clone(),
                title: "Song".into(),
                copies: Some(1),
                set_video_ids: vec!["SET1".into()],
                ..Track::default()
            }],
            ..PlaylistData::default()
        });
        assert_eq!(shown.tracks.len(), 1);
        assert_eq!(shown.tracks[0].copies, Some(2));
        assert_eq!(shown.tracks[0].set_video_ids.len(), 2);
        assert_eq!(shown.duplicates, 1);
    }
}
