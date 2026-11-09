import React, { useEffect, useRef, useState } from "react";
import {
  X, Play, Pause, SkipBack, SkipForward, Shuffle, Repeat, Repeat1,
  Heart, Volume2, Volume1, VolumeX, Music, ListPlus
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime } from "../context/player/live";
import { useAddToPlaylist } from "../context/PlaylistPickerContext";
import { ArtistLink } from "./MainViews/shared";
import { formatTime } from "../utils/time";
import { useModalA11y } from "../hooks/useModalA11y";
import { seekKeys, volumeKeys } from "../utils/a11y";
import { useLyricsOffset } from "../context/player/lyricsOffset";
import { useTimelineDrag } from "../hooks/useTimelineDrag";

// Velocidades oferecidas no seletor do "Tocando agora" (clicar avança para a próxima)
const RATE_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2];

export const NowPlaying = () => {
  const {
    currentTrack, isPlaying, duration, volume, isMuted,
    repeatMode, setRepeatMode, isShuffle, setIsShuffle,
    togglePlay, nextTrack, prevTrack, seekTo, changeVolume, toggleMute,
    toggleLike, isLiked, showNowPlaying, setShowNowPlaying, isMiniPlayer,
    playbackRate, setPlaybackRate,
    lyrics, lyricsSynced, lyricsLoading,
    lyricsFontSize // #14: tamanho da fonte das letras (aplicado como var no container)
  } = useAudioPlayer();
  const { openAddToPlaylist } = useAddToPlaylist();
  const currentTime = usePlaybackTime();
  const [lyricsOffset] = useLyricsOffset(currentTrack.id);

  // #85: scrub arrastável (clique = seek; arrastar = preview do tempo + seek ao soltar)
  const { isDragging, dragTime, bind: timelineDrag } = useTimelineDrag({ duration, onSeek: seekTo });

  const [brokenCover, setBrokenCover] = useState(null);
  const activeLineRef = useRef(null);
  const scrollRef = useRef(null);

  const open = showNowPlaying && !isMiniPlayer;

  const activeIndex = !lyricsSynced
    ? -1
    : lyrics.reduce((latest, line, idx) => (currentTime + lyricsOffset >= line.time ? idx : latest), -1); // -1: intro sem destaque

  // Esc, foco preso e pilha de modais (Esc fecha só o do topo)
  const dialogRef = useModalA11y(open, () => setShowNowPlaying(false));

  useEffect(() => {
    if (!open || !activeLineRef.current || !scrollRef.current) return;
    const c = scrollRef.current;
    const el = activeLineRef.current;
    c.scrollTo({
      top: Math.max(0, el.offsetTop - c.offsetHeight / 2 + el.offsetHeight / 2),
      behavior: "smooth"
    });
  }, [activeIndex, open]);

  // Faixa nova: letra simples não tem linha ativa, então a rolagem da faixa anterior ficaria onde estava
  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
  }, [currentTrack.id]);

  if (!open) return null;

  const coverBroken = !currentTrack.cover || brokenCover === currentTrack.cover;
  // Durante o arrasto o preenchimento e o tempo seguem o preview, não a posição real
  const displayTime = isDragging && dragTime !== null ? dragTime : currentTime;
  const progress = duration > 0 ? (displayTime / duration) * 100 : 0;
  const liked = isLiked(currentTrack.id);

  const cycleRepeat = () =>
    setRepeatMode(repeatMode === "all" ? "one" : repeatMode === "one" ? "off" : "all");

  // Velocidade de reprodução: clicar avança para a próxima da lista (dá a volta completa)
  const cycleRate = () => {
    const at = RATE_STEPS.indexOf(playbackRate);
    setPlaybackRate(RATE_STEPS[(at + 1) % RATE_STEPS.length] ?? 1);
  };

  const VolIcon = isMuted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  return (
    <div ref={dialogRef} className="np-backdrop animate-fade-in" role="dialog" aria-modal="true" aria-label="Tocando agora">
      {!coverBroken && (
        <div className="np-bg-img" style={{ backgroundImage: `url(${currentTrack.cover})` }} />
      )}
      <div className="np-bg-glow" />

      <button className="np-close" onClick={() => setShowNowPlaying(false)} title="Fechar (Esc)">
        <X size={22} />
      </button>

      <div className="np-layout">
        <section className="np-main">
          <div className={`np-cover-wrap ${isPlaying ? "playing" : ""}`}>
            {coverBroken ? (
              <div className="np-cover np-cover-fallback"><Music size={80} /></div>
            ) : (
              <img
                className="np-cover"
                src={currentTrack.cover}
                alt={currentTrack.title}
                onError={() => setBrokenCover(currentTrack.cover)}
              />
            )}
          </div>

          <div className="np-meta">
            <h1 className="np-title" title={currentTrack.title}>{currentTrack.title}</h1>
            <p className="np-artist"><ArtistLink track={currentTrack} /></p>
            {currentTrack.album && <p className="np-album">{currentTrack.album}</p>}
          </div>

          <div className="np-seek">
            <span className="np-time">{formatTime(displayTime)}</span>
            <div className="np-seek-track" {...timelineDrag} {...seekKeys({ current: currentTime, duration, onSeek: seekTo })}>
              <div className="np-seek-fill" style={{ width: `${progress}%` }} />
            </div>
            <span className="np-time">{formatTime(duration)}</span>
          </div>

          <div className="np-controls">
            <button className={`np-btn ${isShuffle ? "active" : ""}`} onClick={() => setIsShuffle(!isShuffle)} title="Aleatório">
              <Shuffle size={19} />
            </button>
            <button className="np-btn" onClick={prevTrack} title="Anterior"><SkipBack size={24} /></button>
            <button className="np-play" onClick={togglePlay} title={isPlaying ? "Pausar" : "Reproduzir"}>
              {isPlaying ? <Pause size={28} fill="currentColor" /> : <Play size={28} fill="currentColor" />}
            </button>
            <button className="np-btn" onClick={nextTrack} title="Próxima"><SkipForward size={24} /></button>
            <button className={`np-btn ${repeatMode !== "off" ? "active" : ""}`} onClick={cycleRepeat} title="Repetir">
              {repeatMode === "one" ? <Repeat1 size={19} /> : <Repeat size={19} />}
            </button>
          </div>

          <div className="np-extra">
            <button
              className={`np-btn ${liked ? "liked" : ""}`}
              onClick={() => toggleLike(currentTrack.id)}
              title={liked ? "Remover dos favoritos" : "Favoritar"}
            >
              <Heart size={20} fill={liked ? "currentColor" : "none"} />
            </button>
            <button
              className="np-btn"
              onClick={() => openAddToPlaylist(currentTrack)}
              disabled={!currentTrack.id}
              title="Adicionar à playlist"
            >
              <ListPlus size={20} />
            </button>
            <button
              className="np-btn np-rate"
              onClick={cycleRate}
              title={`Velocidade de reprodução: ${RATE_STEPS.join("×, ")}× (clique para mudar)`}
              aria-label={`Velocidade de reprodução ${playbackRate}×, clique para mudar`}
            >
              {playbackRate}×
            </button>
            <div className="np-volume">
              <button className="np-btn" onClick={toggleMute} title={isMuted ? "Desmutar" : "Mutar"}>
                <VolIcon size={20} />
              </button>
              <input
                type="range" min="0" max="1" step="0.01"
                value={isMuted ? 0 : volume}
                onChange={(e) => changeVolume(parseFloat(e.target.value))}
                {...volumeKeys({ value: isMuted ? 0 : volume, onChange: changeVolume })}
                className="volume-slider"
                aria-label="Volume"
                aria-valuetext={`${Math.round((isMuted ? 0 : volume) * 100)}%`}
                title={`${Math.round((isMuted ? 0 : volume) * 100)}%`}
                style={{ "--volume-percent": `${(isMuted ? 0 : volume) * 100}%` }}
              />
            </div>
          </div>
        </section>

        {/* #14: a var de fonte vale para as linhas de letra do "Tocando agora" */}
        <aside className="np-lyrics custom-scrollbar" ref={scrollRef} style={{ "--lyrics-font-size": `${lyricsFontSize}px` }}>
          {lyrics.length > 0 ? (
            lyrics.map((line, idx) => {
              const isActive = idx === activeIndex;
              const cls = !lyricsSynced ? "plain" : isActive ? "active" : idx < activeIndex ? "past" : "";
              return (
                <p
                  key={idx}
                  ref={isActive ? activeLineRef : null}
                  className={`np-line ${cls}`}
                  onClick={lyricsSynced ? () => seekTo(Math.max(0, line.time - lyricsOffset)) : undefined}
                >
                  {line.text}
                </p>
              );
            })
          ) : (
            <div className="np-no-lyrics">
              <Music size={40} />
              <p>{lyricsLoading ? "Buscando letra..." : currentTrack.id ? "Nenhuma letra disponível." : "Nenhuma faixa em reprodução."}</p>
            </div>
          )}
        </aside>
      </div>
    </div>
  );
};
