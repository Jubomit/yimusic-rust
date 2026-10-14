import React, { useEffect, useMemo } from "react";
import { Heart, Play, Shuffle, Clock, Music } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, TrackRow } from "./shared";
import { shuffleList } from "../../utils/shuffle";

export const LikedView = () => {
  const { likedTrackIds, likedTracksData, setLikedTrackIds, playTrack } = useAudioPlayer();
  const { data, loading, error, reload } = useYtm("liked", () => ytm.liked());

  // Curtidas da conta passam a valer também localmente (coração aceso nas outras telas)
  useEffect(() => {
    if (!data?.tracks?.length) return;
    setLikedTrackIds((prev) => {
      const merged = new Set([...prev, ...data.tracks.map((t) => t.id)]);
      return merged.size === prev.length ? prev : [...merged];
    });
  }, [data, setLikedTrackIds]);

  // Faixas da conta + curtidas nesta sessão, respeitando descurtidas
  const likedTracks = useMemo(() => {
    const byId = new Map();
    for (const t of data?.tracks || []) byId.set(t.id, t);
    for (const t of Object.values(likedTracksData)) if (!byId.has(t.id)) byId.set(t.id, t);
    return [...byId.values()].filter((t) => likedTrackIds.includes(t.id));
  }, [data, likedTracksData, likedTrackIds]);

  return (
    <div className="liked-view animate-fade-in">
      <div className="playlist-detail-hero liked-hero">
        <div className="detail-cover-box liked-box">
          <Heart size={80} fill="#ffffff" />
        </div>
        <div className="detail-meta">
          <span className="detail-type">PLAYLIST AUTOMÁTICA</span>
          <h1 className="detail-title">Músicas Curtidas</h1>
          <p className="detail-desc">Suas músicas curtidas no YouTube Music.</p>
          <div className="detail-stats">
            <span>Você • {likedTracks.length} músicas</span>
          </div>

          <div className="detail-actions-row">
            {likedTracks.length > 0 && (
              <>
                <button className="hero-play-btn" onClick={() => playTrack(likedTracks[0], likedTracks)}>
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir Tudo</span>
                </button>
                <button
                  className="hero-shuffle-btn"
                  onClick={() => {
                    const shuffled = shuffleList(likedTracks);
                    playTrack(shuffled[0], shuffled);
                  }}
                >
                  <Shuffle size={18} />
                  <span>Aleatório</span>
                </button>
              </>
            )}
          </div>
        </div>
      </div>

      <div className="tracks-table-container">
        <AsyncState loading={loading && likedTracks.length === 0} error={likedTracks.length === 0 ? error : null} onRetry={reload} variant="list" />
        {likedTracks.length > 0 ? (
          <div className="top-tracks-table">
            <div className="tracks-table-header">
              <span className="th-num">#</span>
              <span className="th-title">TÍTULO</span>
              <span className="th-album">ÁLBUM</span>
              <span className="th-time">
                <Clock size={15} />
              </span>
              <span className="th-action"></span>
            </div>
            {likedTracks.map((track, idx) => (
              <TrackRow key={track.id} track={track} queue={likedTracks} index={idx} />
            ))}
          </div>
        ) : (
          !loading &&
          !error && (
            <div className="empty-state-box">
              <Music size={48} className="empty-icon" />
              <h3>Nenhuma música curtida ainda</h3>
              <p>Clique no coração de uma música para salvá-la aqui e na sua conta.</p>
            </div>
          )
        )}
      </div>
    </div>
  );
};
