use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use yimusic_types::{
    AppError, ArtistData, HomeData, LibraryData, LyricsData, PlaylistData, RelatedData, Track,
};

use crate::innertube::playlist_utils::{
    build_move_before, build_remove, copies_to_remove, find_duplicate,
    set_video_id_from_add_response, Duplicate, EditResult,
};
use crate::innertube::{account, edit, next, pages, Client, InnertubeError};
use crate::lyrics::{plain_lines, LrclibError};
use crate::service::Ytm;

const MEMBERS_TTL: Duration = Duration::from_secs(60);
const MEMBERS_MAX: usize = 20;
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
        if track.title.is_empty() {
            "Outra versão desta música já está nesta playlist.".to_owned()
        } else {
            format!(
                "Outra versão desta música (\"{}\") já está nesta playlist.",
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

    fn remember_added(&self, pid: &str, video_id: &str) {
        self.invalidate_playlist_page(pid);
        let mut inner = self.lock();
        if let Some((_, _, tracks)) = inner.members.iter_mut().find(|(p, _, _)| p == pid) {
            if !tracks.iter().any(|t| t.id == video_id) {
                tracks.push(Track {
                    id: video_id.to_owned(),
                    copies: Some(1),
                    ..Track::default()
                });
            }
        }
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
        let tracks = match self.known_members(client, pid, fresh).await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("leitura da playlist para checar duplicata falhou: {e}");
                return None;
            }
        };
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

    pub async fn playlist_add(
        &self,
        playlist_id: &str,
        video_id: &str,
        force: bool,
    ) -> Result<(), AppError> {
        let pid = user_playlist_id(playlist_id).ok_or_else(AppError::invalid)?;
        let c = self.personal_client().map_err(AppError::from)?;
        let _guard = self.lock_playlist(&pid).await;
        if !force {
            if let Some(dup) = self.existing_copy(&c, &pid, video_id, false).await {
                return Err(dup);
            }
        }
        let action = add_action(video_id, force);
        let (result, _) = edit::edit_playlist(&c, &pid, vec![action])
            .await
            .map_err(AppError::from)?;
        if result == EditResult::Ok {
            self.remember_added(&pid, video_id);
            return Ok(());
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
        let before: HashSet<String> = known
            .and_then(|tracks| tracks.iter().find(|t| t.id == new_video_id))
            .map(|t| t.set_video_ids.iter().cloned().collect())
            .unwrap_or_default();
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
            new_set = fresh
                .tracks
                .iter()
                .find(|t| t.id == new_video_id)
                .and_then(|t| {
                    t.set_video_ids
                        .iter()
                        .find(|s| !before.contains(*s))
                        .cloned()
                });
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
            title: "Bohemian Rhapsody".into(),
            ..Track::default()
        };
        let e = duplicate_error(&Duplicate::Version(&t));
        assert!(e.duplicate && e.version && e.message.contains("Bohemian Rhapsody"));
        let e = duplicate_error(&Duplicate::Exact(&t));
        assert!(e.duplicate && !e.version && e.message == "A faixa já está nesta playlist.");
    }
}
