import React, { useState } from "react";
import { Play, Heart, Loader2, WifiOff, RefreshCw, KeyRound } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";

export const formatDuration = (secs) => {
  if (!secs) return "";
  const mins = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${mins}:${s < 10 ? "0" : ""}${s}`;
};

// Estados de carregamento / erro de qualquer consulta ao YouTube Music
export const AsyncState = ({ loading, error, onRetry, label = "Carregando do YouTube Music..." }) => {
  if (loading) {
    return (
      <div className="empty-state-box">
        <Loader2 size={40} className="empty-icon animate-spin" />
        <h3>{label}</h3>
      </div>
    );
  }
  if (error?.needsCookie) return <ReconnectNotice message={error.message} />;
  if (error) {
    return (
      <div className="empty-state-box">
        <WifiOff size={40} className="empty-icon" />
        <h3>{error.message}</h3>
        {onRetry && (
          <button className="storage-btn" onClick={onRetry}>
            <RefreshCw size={15} />
            <span>Tentar novamente</span>
          </button>
        )}
      </div>
    );
  }
  return null;
};

// Sessão por código não acessa dados pessoais: oferece reconectar pela janela do Google
const ReconnectNotice = ({ message }) => {
  const { reconnectWithCookies } = useAudioPlayer();
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState("");
  const handleClick = async () => {
    setBusy(true);
    setFeedback("");
    try {
      const res = await reconnectWithCookies();
      if (!res?.success && !res?.cancelled) setFeedback(res?.error || "Não foi possível reconectar.");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="empty-state-box">
      <KeyRound size={40} className="empty-icon" />
      <h3>{message}</h3>
      {feedback && <p>{feedback}</p>}
      <button className="storage-btn" onClick={handleClick} disabled={busy}>
        {busy ? <Loader2 size={15} className="animate-spin" /> : <KeyRound size={15} />}
        <span>{busy ? "Aguardando login..." : "Reconectar pela janela do Google"}</span>
      </button>
    </div>
  );
};

// Cartão "escolha rápida"
export const TrackCard = ({ track, queue }) => {
  const { playTrack, currentTrack, isPlaying, toggleLike, isLiked } = useAudioPlayer();
  const active = currentTrack.id === track.id;
  return (
    <div className={`quick-pick-item ${active ? "is-active" : ""}`} onClick={() => playTrack(track, queue)}>
      <div className="qp-thumb-wrap">
        <img src={track.cover} alt={track.title} loading="lazy" />
        <div className={`qp-play-badge ${active && isPlaying ? "playing" : ""}`}>
          <Play size={16} fill="currentColor" />
        </div>
      </div>
      <div className="qp-details">
        <span className="qp-title">{track.title}</span>
        <span className="qp-artist">{track.artist}</span>
      </div>
      <button
        className={`qp-fav-btn ${isLiked(track.id) ? "liked" : ""}`}
        onClick={(e) => {
          e.stopPropagation();
          toggleLike(track);
        }}
        title="Favoritar"
      >
        <Heart size={16} fill={isLiked(track.id) ? "currentColor" : "none"} />
      </button>
    </div>
  );
};

// Linha de tabela de faixas
export const TrackRow = ({ track, queue, index }) => {
  const { playTrack, currentTrack, isPlaying, toggleLike, isLiked } = useAudioPlayer();
  const active = currentTrack.id === track.id;
  const liked = isLiked(track.id);
  return (
    <div className={`top-track-row ${active ? "is-active" : ""}`} onClick={() => playTrack(track, queue)}>
      {index !== undefined && (
        <span className="rank-num">
          {active && isPlaying ? (
            <div className="mini-bars-playing">
              <span></span>
              <span></span>
              <span></span>
            </div>
          ) : (
            index + 1
          )}
        </span>
      )}
      <img src={track.cover} alt={track.title} className="track-row-thumb" loading="lazy" />
      <div className="track-row-meta">
        <span className="track-row-title">{track.title}</span>
        <span className="track-row-artist">{track.artist}</span>
      </div>
      <span className="track-row-album">{track.album}</span>
      <span className="track-row-plays">{formatDuration(track.duration)}</span>
      <button
        className={`track-row-like-btn ${liked ? "liked" : ""}`}
        title={liked ? "Remover das curtidas" : "Curtir"}
        onClick={(e) => {
          e.stopPropagation();
          toggleLike(track);
        }}
      >
        <Heart size={16} fill={liked ? "currentColor" : "none"} />
      </button>
    </div>
  );
};

// Cartão de playlist/álbum (a lista de faixas é carregada ao abrir)
export const PlaylistCard = ({ playlist, onOpen }) => (
  <div className="playlist-card glass-panel" onClick={() => onOpen(playlist)}>
    <div className="card-thumb-wrap">
      <img src={playlist.cover} alt={playlist.title} loading="lazy" />
    </div>
    <div className="card-info">
      <h3 className="card-title">{playlist.title}</h3>
      <p className="card-subtitle">{playlist.subtitle}</p>
    </div>
  </div>
);
