import React from "react";
import { 
  Play, 
  Pause, 
  SkipBack, 
  SkipForward, 
  Heart, 
  Maximize2, 
  Mic2, 
  X,
  ListPlus
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime } from "../context/player/live";
import { useAddToPlaylist } from "../context/PlaylistPickerContext";
import { CoverImage } from "./MainViews/shared";

export const MiniPlayer = () => {
  const {
    currentTrack,
    isPlaying,
    duration,
    togglePlay,
    nextTrack,
    prevTrack,
    toggleLike,
    isLiked,
    isMiniPlayer,
    setIsMiniPlayer,
    showLyrics,
    setShowLyrics
  } = useAudioPlayer();

  const { openAddToPlaylist } = useAddToPlaylist();
  const currentTime = usePlaybackTime();

  if (!isMiniPlayer) return null;

  const progress = duration > 0 ? (currentTime / duration) * 100 : 0;

  return (
    <div className="mini-player-overlay">
      <div 
        className="mini-player-card glass-panel"
        style={{
          "--accent": currentTrack.color || "#ff0033"
        }}
      >
        {/* Glow de fundo */}
        <div 
          className="mini-ambient-glow" 
          style={{ background: currentTrack.color || "#ff0033" }}
        ></div>

        {/* Barra superior de controle do mini-player */}
        <div className="mini-topbar">
          <div className="mini-logo">
            <span className="mini-dot"></span>
            <span>YiMusic Mini</span>
          </div>
          <div className="mini-top-actions">
            <button
              className="mini-icon-btn"
              title="Expandir para o App Completo"
              onClick={() => setIsMiniPlayer(false)}
            >
              <Maximize2 size={13} />
            </button>
            <button
              className="mini-icon-btn"
              title="Fechar Mini-Player"
              onClick={() => setIsMiniPlayer(false)}
            >
              <X size={14} />
            </button>
          </div>
        </div>

        {/* Corpo do Mini Player */}
        <div className="mini-body">
          <div className="mini-thumb-wrap">
            <CoverImage src={currentTrack.cover} alt={currentTrack.title} className="mini-thumb" />
          </div>

          <div className="mini-details">
            <h4 className="mini-title" title={currentTrack.title}>{currentTrack.title}</h4>
            <p className="mini-artist" title={currentTrack.artist}>{currentTrack.artist}</p>

            <div className="mini-controls-row">
              <button 
                className={`mini-like-btn ${isLiked(currentTrack.id) ? "liked" : ""}`}
                onClick={() => toggleLike(currentTrack.id)}
              >
                <Heart size={15} fill={isLiked(currentTrack.id) ? "currentColor" : "none"} />
              </button>

              <button
                className="mini-like-btn"
                title="Adicionar à playlist"
                disabled={!currentTrack.id}
                onClick={() => openAddToPlaylist(currentTrack)}
              >
                <ListPlus size={15} />
              </button>

              <button className="mini-ctrl-btn" onClick={prevTrack}>
                <SkipBack size={15} />
              </button>

              <button className="mini-play-btn" onClick={togglePlay}>
                {isPlaying ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
              </button>

              <button className="mini-ctrl-btn" onClick={nextTrack}>
                <SkipForward size={15} />
              </button>

              <button 
                className={`mini-lyrics-btn ${showLyrics ? "active" : ""}`}
                onClick={() => setShowLyrics(!showLyrics)}
                title="Letras Sincronizadas"
              >
                <Mic2 size={14} />
              </button>
            </div>
          </div>
        </div>

        {/* Mini barra de progresso inferior */}
        <div className="mini-progress-bar">
          <div className="mini-progress-fill" style={{ width: `${progress}%` }}></div>
        </div>
      </div>
    </div>
  );
};
