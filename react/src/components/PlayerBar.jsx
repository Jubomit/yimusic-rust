import React, { useRef, useState } from "react";
import { 
  Play, 
  Pause, 
  SkipBack, 
  SkipForward, 
  Shuffle, 
  Repeat, 
  Repeat1, 
  Volume2, 
  Volume1, 
  VolumeX, 
  Heart, 
  Mic2, 
  ListMusic, 
  SlidersHorizontal, 
  Activity,
  Maximize2,
  PictureInPicture2,
  ListPlus
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime, useSpectrumFrames } from "../context/player/live";
import { useAddToPlaylist } from "../context/PlaylistPickerContext";
import { ArtistLink, CoverImage } from "./MainViews/shared";
import { formatTime } from "../utils/time";
import { seekKeys, volumeKeys } from "../utils/a11y";

export const PlayerBar = () => {
  const {
    currentTrack,
    isPlaying,
    duration,
    volume,
    isMuted,
    repeatMode,
    setRepeatMode,
    isShuffle,
    setIsShuffle,
    togglePlay,
    nextTrack,
    prevTrack,
    seekTo,
    changeVolume,
    toggleMute,
    toggleLike,
    isLiked,
    showLyrics,
    setShowLyrics,
    showVisualizer,
    setShowVisualizer,
    showEqualizer,
    setShowEqualizer,
    showQueue,
    setShowQueue,
    setShowNowPlaying,
    isMiniPlayer,
    setIsMiniPlayer,
    isAd,
    isBuffering,
    playbackRate,
    setPlaybackRate
  } = useAudioPlayer();
  const currentTime = usePlaybackTime();

  // Espectro: escreve direto no DOM (brilho do Play e mini barras), sem re-renderizar a barra ~30x/s
  const playBtnRef = useRef(null);
  const barsRef = useRef(null);
  useSpectrumFrames(isPlaying, (data) => {
    let sum = 0;
    for (let i = 0; i < 8; i++) sum += data[i] || 0;
    playBtnRef.current?.style.setProperty("--glow", (0.55 + Math.min(1, sum / 8 / 255) * 0.45).toFixed(3));
    const bars = barsRef.current?.children;
    if (!bars) return;
    const level = (v, div) => Math.min(1, Math.max(0.2, (v || 0) / div / 100)).toFixed(3);
    bars[0].style.transform = `scaleY(${level(data[2], 2.5)})`;
    bars[1].style.transform = `scaleY(${level(data[6], 2.2)})`;
    bars[2].style.transform = `scaleY(${level(data[12], 2.8)})`;
  });

  const { openAddToPlaylist } = useAddToPlaylist();
  const [hoverTime, setHoverTime] = useState(null);
  const [isHoveringTimeline, setIsHoveringTimeline] = useState(false);

  const progressPercent = duration > 0 ? (currentTime / duration) * 100 : 0;

  // Lógica do botão de repetição: all -> one -> off
  const handleRepeatCycle = () => {
    if (repeatMode === "all") setRepeatMode("one");
    else if (repeatMode === "one") setRepeatMode("off");
    else setRepeatMode("all");
  };

  const handleTimelineClick = (e) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const clickX = e.clientX - rect.left;
    const clickRatio = Math.max(0, Math.min(1, clickX / rect.width));
    seekTo(clickRatio * duration);
  };

  const handleTimelineMouseMove = (e) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const clickX = e.clientX - rect.left;
    const ratio = Math.max(0, Math.min(1, clickX / rect.width));
    setHoverTime(ratio * duration);
  };

  const getVolumeIcon = () => {
    if (isMuted || volume === 0) return <VolumeX size={19} />;
    if (volume < 0.5) return <Volume1 size={19} />;
    return <Volume2 size={19} />;
  };

  return (
    <footer 
      className="playerbar"
      style={{
        "--track-accent": currentTrack.color || "#ff0033",
        "--track-glow": `${currentTrack.color || "#ff0033"}25`
      }}
    >
      {/* Luz ambiente reflexiva inferior */}
      <div className="playerbar-ambient-glow"></div>

      {/* SEÇÃO ESQUERDA: Faixa Atual */}
      <div className="player-track-info">
        <div className="player-thumb-wrapper">
          <CoverImage
            src={currentTrack.cover}
            alt={currentTrack.title}
            className={`player-thumb ${isPlaying ? "playing" : ""}`}
          />
          <button 
            className="thumb-expand-btn"
            title="Tocando agora (tela cheia)"
            onClick={() => setShowNowPlaying(true)}
          >
            <Maximize2 size={13} />
          </button>
        </div>

        <div className="player-meta">
          <div className="track-title-row">
            <span className="player-title" title={currentTrack.title}>
              {isAd ? "Anúncio do YouTube Music…" : isBuffering ? `${currentTrack.title} (carregando…)` : currentTrack.title}
            </span>
          </div>
          <div className="track-artist-row">
            <ArtistLink track={currentTrack} className="player-artist" />
            <span className="bullet-sep">•</span>
            <span className="player-album">{currentTrack.album}</span>
          </div>
        </div>

        <div className="track-fav-actions">
          <button 
            className={`like-btn ${isLiked(currentTrack.id) ? "liked" : ""}`}
            title={isLiked(currentTrack.id) ? "Remover dos favoritos" : "Marcar como favorito"}
            onClick={() => toggleLike(currentTrack.id)}
          >
            <Heart 
              size={19} 
              fill={isLiked(currentTrack.id) ? "currentColor" : "none"} 
            />
          </button>

          <button
            className="quick-pip-btn"
            title="Adicionar à playlist"
            disabled={!currentTrack.id}
            onClick={() => openAddToPlaylist(currentTrack)}
          >
            <ListPlus size={18} />
          </button>

          <button
            className="quick-pip-btn quick-pip-secondary"
            title="Alternar Mini-Player"
            onClick={() => setIsMiniPlayer(!isMiniPlayer)}
          >
            <PictureInPicture2 size={17} />
          </button>
        </div>
      </div>

      {/* SEÇÃO CENTRAL: Controles & Linha do Tempo */}
      <div className="player-controls-container">
        <div className="player-buttons-row">
          {/* Shuffle */}
          <button 
            className={`ctrl-btn ${isShuffle ? "active" : ""}`}
            title={isShuffle ? "Ordem Aleatória: Ativa" : "Ativar Ordem Aleatória"}
            onClick={() => setIsShuffle(!isShuffle)}
          >
            <Shuffle size={17} />
          </button>

          {/* Anterior */}
          <button 
            className="ctrl-btn" 
            title="Faixa Anterior"
            onClick={prevTrack}
          >
            <SkipBack size={20} />
          </button>

          {/* Play / Pause Principal com Brilho Pulsante */}
          <button 
            className={`main-play-btn ${isPlaying ? "is-playing" : ""}`}
            title={isPlaying ? "Pausar (Espaço)" : "Reproduzir (Espaço)"}
            aria-label={isPlaying ? "Pausar" : "Reproduzir"}
            onClick={togglePlay}
            ref={playBtnRef}
          >
            {isPlaying ? (
              <Pause size={22} fill="currentColor" className="pause-icon" aria-hidden="true" />
            ) : (
              <Play size={22} fill="currentColor" className="play-icon" aria-hidden="true" />
            )}
          </button>

          {/* Próxima */}
          <button 
            className="ctrl-btn" 
            title="Próxima Faixa"
            onClick={nextTrack}
          >
            <SkipForward size={20} />
          </button>

          {/* Repeat */}
          <button 
            className={`ctrl-btn ${repeatMode !== "off" ? "active" : ""}`}
            title={
              repeatMode === "one" 
                ? "Repetir Faixa Atual" 
                : repeatMode === "all" 
                ? "Repetir Todas" 
                : "Repetição Desativada"
            }
            onClick={handleRepeatCycle}
          >
            {repeatMode === "one" ? <Repeat1 size={18} /> : <Repeat size={18} />}
          </button>
        </div>

        {/* Linha do Tempo e Barra de Progresso */}
        <div className="player-timeline-row">
          <span className="time-display">{formatTime(currentTime)}</span>

          <div 
            className="timeline-track-wrapper"
            onClick={handleTimelineClick}
            {...seekKeys({ current: currentTime, duration, onSeek: seekTo })}
            onMouseEnter={() => setIsHoveringTimeline(true)}
            onMouseLeave={() => {
              setIsHoveringTimeline(false);
              setHoverTime(null);
            }}
            onMouseMove={handleTimelineMouseMove}
          >
            <div className="timeline-track-bg">
              {/* Progresso de Reprodução */}
              <div 
                className="timeline-progress-fill"
                style={{ width: `${progressPercent}%` }}
              >
                <div className="timeline-scrubber-handle"></div>
              </div>

              {/* Tooltip de Pré-visualização de Tempo */}
              {isHoveringTimeline && hoverTime !== null && (
                <div 
                  className="timeline-tooltip"
                  style={{ left: `${(hoverTime / duration) * 100}%` }}
                >
                  {formatTime(hoverTime)}
                </div>
              )}
            </div>
          </div>

          <span className="time-display duration">{formatTime(duration)}</span>
        </div>
      </div>

      {/* SEÇÃO DIREITA: Ferramentas, Áudio e Volume */}
      <div className="player-tools-group">
        {/* Velocidade de reprodução (discreta: só aparece quando está longe de 1×) */}
        {playbackRate !== 1 && (
          <button
            type="button"
            className="tool-icon-btn rate-chip"
            title={`Velocidade ${playbackRate}× — clique para voltar a 1×`}
            aria-label={`Velocidade de reprodução ${playbackRate}×, clique para voltar a 1×`}
            onClick={() => setPlaybackRate(1)}
          >
            {playbackRate}×
          </button>
        )}

        {/* Visualizador de Áudio em Tempo Real */}
        <button 
          className={`tool-icon-btn ${showVisualizer ? "active" : ""}`}
          title="Espectro Visualizador de Áudio"
          onClick={() => setShowVisualizer(!showVisualizer)}
        >
          <Activity size={18} />
          {isPlaying && (
            <span className="mini-bars-indicator" ref={barsRef}>
              <span></span>
              <span></span>
              <span></span>
            </span>
          )}
        </button>

        {/* Letras Sincronizadas */}
        <button 
          className={`tool-icon-btn ${showLyrics ? "active" : ""}`}
          title="Letras Sincronizadas (Karaokê)"
          onClick={() => setShowLyrics(!showLyrics)}
        >
          <Mic2 size={18} />
        </button>

        {/* Equalizador de Áudio */}
        <button 
          className={`tool-icon-btn ${showEqualizer ? "active" : ""}`}
          title="Equalizador DSP"
          onClick={() => setShowEqualizer(!showEqualizer)}
        >
          <SlidersHorizontal size={18} />
        </button>

        {/* Fila de Espera */}
        <button 
          className={`tool-icon-btn ${showQueue ? "active" : ""}`}
          title="Fila de Reprodução"
          onClick={() => setShowQueue(!showQueue)}
        >
          <ListMusic size={18} />
        </button>

        {/* Controle Deslizante de Volume */}
        <div className="volume-slider-box">
          <button 
            className="volume-mute-btn" 
            title={isMuted ? "Desmutar" : "Mutar"}
            onClick={toggleMute}
          >
            {getVolumeIcon()}
          </button>
          
          <input
            type="range"
            min="0"
            max="1"
            step="0.01"
            value={isMuted ? 0 : volume}
            onChange={(e) => changeVolume(parseFloat(e.target.value))}
            {...volumeKeys({ value: isMuted ? 0 : volume, onChange: changeVolume })}
            className="volume-slider"
            aria-label="Volume"
            aria-valuetext={`${Math.round((isMuted ? 0 : volume) * 100)}%`}
            title={`${Math.round((isMuted ? 0 : volume) * 100)}%`}
            style={{
              "--volume-percent": `${(isMuted ? 0 : volume) * 100}%`
            }}
          />
        </div>
      </div>
    </footer>
  );
};
