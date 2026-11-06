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
  ListPlus,
  Volume2,
  VolumeX,
  Minus
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime } from "../context/player/live";
import { useAddToPlaylist } from "../context/PlaylistPickerContext";
import { ArtistLink, CoverImage } from "./MainViews/shared";
import { formatTime } from "../utils/time";
import { seekKeys } from "../utils/a11y";

export const MiniPlayer = () => {
  const {
    currentTrack,
    isPlaying,
    duration,
    isMuted,
    toggleMute,
    togglePlay,
    nextTrack,
    prevTrack,
    seekTo,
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

  const isElectron = typeof window !== "undefined" && !!window.electronAPI?.isElectron;
  const progress = duration > 0 ? Math.min(100, (currentTime / duration) * 100) : 0;
  const liked = isLiked(currentTrack.id);

  const handleSeekClick = (e) => {
    if (!duration) return;
    const rect = e.currentTarget.getBoundingClientRect();
    if (!rect.width) return;
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    seekTo(ratio * duration);
  };

  const handleOpenAddToPlaylist = () => {
    if (!currentTrack.id) return;
    if (isElectron) setIsMiniPlayer(false);
    openAddToPlaylist(currentTrack);
  };

  const handleToggleLyrics = () => {
    if (isElectron) {
      setIsMiniPlayer(false);
      setShowLyrics(true);
      return;
    }
    setShowLyrics(!showLyrics);
  };

  return (
    <div className={`mini-player-overlay${isElectron ? " is-native-window" : ""}`}>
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

        {/* Barra superior arrastável na janela flutuante */}
        <div className="mini-topbar">
          <div className="mini-logo">
            <span className="mini-dot"></span>
            <span>YiMusic Mini</span>
            {duration > 0 && (
              <span className="mini-time-readout">
                {formatTime(currentTime)} / {formatTime(duration)}
              </span>
            )}
          </div>
          <div className="mini-top-actions">
            <button
              type="button"
              className="mini-icon-btn"
              title={isMuted ? "Ativar som" : "Silenciar"}
              aria-label={isMuted ? "Ativar som" : "Silenciar"}
              onClick={toggleMute}
            >
              {isMuted ? <VolumeX size={13} /> : <Volume2 size={13} />}
            </button>
            {isElectron && (
              <button
                type="button"
                className="mini-icon-btn"
                title="Minimizar janela"
                aria-label="Minimizar janela"
                onClick={() => window.electronAPI?.minimize?.()}
              >
                <Minus size={13} />
              </button>
            )}
            <button
              type="button"
              className="mini-icon-btn"
              title="Expandir para o App Completo"
              aria-label="Expandir para o App Completo"
              onClick={() => setIsMiniPlayer(false)}
            >
              <Maximize2 size={13} />
            </button>
            <button
              type="button"
              className="mini-icon-btn"
              title="Sair do Mini-Player"
              aria-label="Sair do Mini-Player"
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
            <h4 className="mini-title" title={currentTrack.title}>
              {currentTrack.title}
            </h4>
            <p className="mini-artist">
              <ArtistLink track={currentTrack} />
            </p>

            <div className="mini-controls-row">
              <button
                type="button"
                className={`mini-like-btn ${liked ? "liked" : ""}`}
                title={liked ? "Remover das curtidas" : "Curtir"}
                aria-label={liked ? "Remover das curtidas" : "Curtir"}
                disabled={!currentTrack.id}
                onClick={() => toggleLike(currentTrack)}
              >
                <Heart size={15} fill={liked ? "currentColor" : "none"} />
              </button>

              <button
                type="button"
                className="mini-like-btn"
                title="Adicionar à playlist"
                aria-label="Adicionar à playlist"
                disabled={!currentTrack.id}
                onClick={handleOpenAddToPlaylist}
              >
                <ListPlus size={15} />
              </button>

              <button
                type="button"
                className="mini-ctrl-btn"
                title="Anterior"
                aria-label="Faixa anterior"
                onClick={prevTrack}
              >
                <SkipBack size={15} />
              </button>

              <button
                type="button"
                className="mini-play-btn"
                title={isPlaying ? "Pausar" : "Reproduzir"}
                aria-label={isPlaying ? "Pausar" : "Reproduzir"}
                onClick={togglePlay}
              >
                {isPlaying ? (
                  <Pause size={15} fill="currentColor" />
                ) : (
                  <Play size={15} fill="currentColor" />
                )}
              </button>

              <button
                type="button"
                className="mini-ctrl-btn"
                title="Próxima"
                aria-label="Próxima faixa"
                onClick={nextTrack}
              >
                <SkipForward size={15} />
              </button>

              <button
                type="button"
                className={`mini-lyrics-btn ${showLyrics && !isElectron ? "active" : ""}`}
                onClick={handleToggleLyrics}
                title="Letras Sincronizadas"
                aria-label="Letras Sincronizadas"
              >
                <Mic2 size={14} />
              </button>
            </div>
          </div>
        </div>

        {/* Mini barra de progresso interativa */}
        <div
          className="mini-progress-bar"
          onClick={handleSeekClick}
          {...seekKeys({ current: currentTime, duration, onSeek: seekTo })}
        >
          <div className="mini-progress-fill" style={{ width: `${progress}%` }}></div>
        </div>
      </div>
    </div>
  );
};
