import React, { useMemo, useState } from "react";
import { Play, Shuffle, Clock, Lock, Unlock, SearchX, CopyMinus, Loader2 } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useToast } from "../../context/ToastContext";
import { ytm } from "../../services/ytm";
import { useYtm, invalidateYtmCache } from "../../hooks/useYtm";
import { AsyncState, CoverImage, EmptyState, TrackRow, TrackToolbar } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { filterTracks, sortTracks } from "../../utils/trackFilter";

export const PlaylistDetailView = ({ playlist }) => {
  const { playTrack, isPlaylistPrivate, togglePrivatePlaylist } = useAudioPlayer();
  const { showToast } = useToast();

  const isAlbum = playlist?.kind === "album";
  const { data, loading, error, reload } = useYtm(
    playlist ? `${isAlbum ? "album" : "playlist"}:${isAlbum ? playlist.browseId : playlist.id}` : null,
    () => (isAlbum ? ytm.album(playlist.browseId) : ytm.playlist(playlist.id))
  );

  const [query, setQuery] = useState("");
  // "Remover repetidas": idle | confirm | busy
  const [dedupeState, setDedupeState] = useState("idle");
  const [sort, setSort] = useState("default");
  const tracks = useMemo(() => data?.tracks || [], [data]);
  // O que o usuário vê é o que toca: Reproduzir, Aleatório e fila usam esta lista
  const visibleTracks = useMemo(() => sortTracks(filterTracks(tracks, query), sort), [tracks, query, sort]);
  const playlistId = data?.id;
  const editable = !isAlbum && !!data?.editable;
  // Estável: TrackRow é memo
  const menuCtx = useMemo(() => (editable && playlistId ? { playlistId, editable: true } : undefined), [editable, playlistId]);
  const duplicates = editable ? data?.duplicates || 0 : 0;

  if (!playlist) return null;

  const removeDuplicates = async () => {
    setDedupeState("busy");
    try {
      const { removed } = await ytm.removeDuplicates(playlistId);
      showToast(removed ? `${removed} cópia${removed > 1 ? "s" : ""} repetida${removed > 1 ? "s" : ""} removida${removed > 1 ? "s" : ""}` : "Nenhuma repetida", "success");
    } catch (e) {
      showToast(e.offline ? "Sem conexão com o YouTube Music" : "Não foi possível remover as repetidas", "error");
    } finally {
      setDedupeState("idle");
      invalidateYtmCache(`playlist:${playlist.id}`);
    }
  };

  const title = data?.name || playlist.title;
  const cover = data?.cover || playlist.cover;
  const description = data?.description || playlist.subtitle;

  return (
    <div className="playlist-detail-view animate-fade-in">
      <div className="playlist-detail-hero">
        <div className="detail-cover-box">{cover && <CoverImage src={cover} alt={title} />}</div>
        <div className="detail-meta">
          <span className="detail-type">{isAlbum ? "ÁLBUM" : "PLAYLIST"}</span>
          <h1 className="detail-title">{title}</h1>
          {description && <p className="detail-desc">{description}</p>}
          <div className="detail-stats">
            <span>YouTube Music{tracks.length ? ` • ${tracks.length} músicas` : ""}</span>
            {duplicates > 0 && (
              <span className="detail-duplicates">
                {" "}
                • {duplicates} repetida{duplicates > 1 ? "s" : ""}
              </span>
            )}
          </div>

          <div className="detail-actions-row">
            {visibleTracks.length > 0 && (
              <>
                <button className="hero-play-btn" onClick={() => playTrack(visibleTracks[0], visibleTracks)}>
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir</span>
                </button>
                <button
                  className="hero-shuffle-btn"
                  onClick={() => {
                    const shuffled = shuffleList(visibleTracks);
                    playTrack(shuffled[0], shuffled);
                  }}
                >
                  <Shuffle size={18} />
                  <span>Aleatório</span>
                </button>
              </>
            )}
            {!isAlbum && playlist.id !== "LM" && (
              <button
                className="hero-shuffle-btn"
                onClick={() =>
                  showToast(
                    togglePrivatePlaylist(playlist.id)
                      ? "Playlist privada: oculta no app"
                      : "Playlist visível novamente",
                    "success"
                  )
                }
              >
                {isPlaylistPrivate(playlist.id) ? <Unlock size={18} /> : <Lock size={18} />}
                <span>{isPlaylistPrivate(playlist.id) ? "Tornar visível" : "Privar"}</span>
              </button>
            )}
          </div>
          {duplicates > 0 &&
            (dedupeState === "idle" ? (
              <button className="detail-dedupe-btn" onClick={() => setDedupeState("confirm")}>
                <CopyMinus size={16} />
                <span>Remover repetidas ({duplicates})</span>
              </button>
            ) : (
              <div className="detail-dedupe-confirm" role="alert">
                <span>Fica 1 cópia de cada música. Remover {duplicates} no YouTube Music?</span>
                <button className="am-btn" onClick={() => setDedupeState("idle")} disabled={dedupeState === "busy"}>
                  Cancelar
                </button>
                <button className="am-btn am-btn-danger-solid" onClick={removeDuplicates} disabled={dedupeState === "busy"}>
                  {dedupeState === "busy" ? <Loader2 size={14} className="animate-spin" /> : null}
                  <span>Remover</span>
                </button>
              </div>
            ))}
        </div>
      </div>

      <div className="tracks-table-container">
        <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
        {!loading && !error && data && tracks.length === 0 && (
          <EmptyState title="Playlist vazia" text="Nenhuma música nesta playlist ainda." />
        )}
        {tracks.length > 0 && (
          <TrackToolbar
            query={query}
            onQuery={setQuery}
            sort={sort}
            onSort={setSort}
            shown={visibleTracks.length}
            total={tracks.length}
          />
        )}
        {tracks.length > 0 && visibleTracks.length === 0 && (
          <div className="empty-state-box">
            <SearchX size={48} className="empty-icon" />
            <h3>Nenhuma música encontrada</h3>
            <p>Nada em “{query.trim()}”. Tente outro título, artista ou álbum.</p>
          </div>
        )}
        {visibleTracks.length > 0 && (
          <div className="top-tracks-table">
            <div className="tracks-table-header">
              <span className="th-num">#</span>
              <span className="th-cover"></span>
              <span className="th-title">TÍTULO</span>
              <span className="th-album">ÁLBUM</span>
              <span className="th-time">
                <Clock size={15} />
              </span>
              <span className="th-action"></span>
            </div>
            {visibleTracks.map((track, idx) => (
              <TrackRow key={track.id} track={track} queue={visibleTracks} index={idx} menuCtx={menuCtx} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
