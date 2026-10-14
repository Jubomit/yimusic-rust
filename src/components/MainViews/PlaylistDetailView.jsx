import React from "react";
import { Play, Shuffle, Clock, Lock, Unlock } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useToast } from "../../context/ToastContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, CoverImage, TrackRow } from "./shared";

export const PlaylistDetailView = ({ playlist }) => {
  const { playTrack, isPlaylistPrivate, togglePrivatePlaylist } = useAudioPlayer();
  const { showToast } = useToast();

  const isAlbum = playlist?.kind === "album";
  const { data, loading, error, reload } = useYtm(
    playlist ? `${isAlbum ? "album" : "playlist"}:${isAlbum ? playlist.browseId : playlist.id}` : null,
    () => (isAlbum ? ytm.album(playlist.browseId) : ytm.playlist(playlist.id))
  );

  if (!playlist) return null;

  const tracks = data?.tracks || [];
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
          </div>

          <div className="detail-actions-row">
            {tracks.length > 0 && (
              <>
                <button className="hero-play-btn" onClick={() => playTrack(tracks[0], tracks)}>
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir</span>
                </button>
                <button
                  className="hero-shuffle-btn"
                  onClick={() => {
                    const shuffled = [...tracks];
                    for (let i = shuffled.length - 1; i > 0; i--) {
                      const j = Math.floor(Math.random() * (i + 1));
                      [shuffled[i], shuffled[j]] = [shuffled[j], shuffled[i]];
                    }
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
        </div>
      </div>

      <div className="tracks-table-container">
        <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
        {tracks.length > 0 && (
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
            {tracks.map((track, idx) => (
              <TrackRow key={track.id} track={track} queue={tracks} index={idx} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
