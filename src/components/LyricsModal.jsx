import React, { useEffect, useRef } from "react";
import { X, Music, Sparkles } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime } from "../context/player/live";
import { CoverImage } from "./MainViews/shared";
import { useModalA11y } from "../hooks/useModalA11y";
import { useLyricsOffset, LYRICS_OFFSET_STEP } from "../context/player/lyricsOffset";

export const LyricsModal = () => {
  const { currentTrack, seekTo, isPlaying, showLyrics, setShowLyrics, lyrics, lyricsSynced, lyricsLoading } = useAudioPlayer();
  const playbackTime = usePlaybackTime();
  // Ajuste manual da sincronia (por faixa): a letra usa o tempo deslocado
  const [offset, nudgeOffset, resetOffset] = useLyricsOffset(currentTrack.id);
  const currentTime = playbackTime + offset;
  const activeLineRef = useRef(null);
  const scrollContainerRef = useRef(null);

  // Encontrar o índice da linha ativa baseado no tempo atual
  // Letra sem tempos (texto simples) não tem linha ativa
  const activeIndex = !lyricsSynced
    ? -1
    : lyrics.reduce((latestIdx, line, idx) => (currentTime >= line.time ? idx : latestIdx), -1); // -1: antes da 1ª linha (intro) nada destaca

  // Rolagem automática suave para manter a estrofe ativa centralizada
  useEffect(() => {
    if (activeLineRef.current && scrollContainerRef.current) {
      const container = scrollContainerRef.current;
      const element = activeLineRef.current;
      
      const elementTop = element.offsetTop;
      const elementHeight = element.offsetHeight;
      const containerHeight = container.offsetHeight;

      const targetScroll = elementTop - containerHeight / 2 + elementHeight / 2;

      container.scrollTo({
        top: Math.max(0, targetScroll),
        behavior: "smooth"
      });
    }
  }, [activeIndex]);

  // Faixa nova: letra simples não tem linha ativa, então a rolagem da faixa anterior ficaria onde estava
  useEffect(() => {
    scrollContainerRef.current?.scrollTo({ top: 0 });
  }, [currentTrack.id]);

  const dialogRef = useModalA11y(showLyrics, () => setShowLyrics(false));

  if (!showLyrics) return null;

  return (
    <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="Letras" className="lyrics-modal-backdrop animate-fade-in">
      {/* Fundo dinâmico com arte do álbum desfocada e iluminação ambiente */}
      <div 
        className="lyrics-ambient-bg" 
        style={{
          backgroundImage: `url(${currentTrack.cover})`,
          "--ambient-color": currentTrack.color || "#ff0055"
        }}
      ></div>
      <div className="lyrics-ambient-overlay"></div>

      {/* Cabeçalho das Letras */}
      <header className="lyrics-header">
        <div className="lyrics-track-info">
          <CoverImage src={currentTrack.cover} alt={currentTrack.title} className="lyrics-thumb" />
          <div className="lyrics-info-text">
            <span className="lyrics-title">{currentTrack.title}</span>
            <span className="lyrics-artist">{currentTrack.artist} • {currentTrack.album}</span>
          </div>
        </div>

        <div className="lyrics-header-actions">
          {lyricsSynced && (
            <div className="lyrics-offset" role="group" aria-label="Ajustar sincronia da letra">
              <button type="button" onClick={() => nudgeOffset(-LYRICS_OFFSET_STEP)} title="Letra atrasada (−0,25 s)">−</button>
              <button type="button" className="lyrics-offset-value" onClick={resetOffset} title="Zerar ajuste" disabled={!offset}>
                {offset === 0 ? "0 s" : `${offset > 0 ? "+" : "−"}${Math.abs(offset).toFixed(2).replace(".", ",")} s`}
              </button>
              <button type="button" onClick={() => nudgeOffset(LYRICS_OFFSET_STEP)} title="Letra adiantada (+0,25 s)">+</button>
            </div>
          )}

          <div className="karaoke-badge">
            <Sparkles size={14} className="sparkle-icon" />
            <span>{lyricsSynced ? "SINCRONIZAÇÃO EM TEMPO REAL" : "LETRA"}</span>
          </div>

          <button 
            className="lyrics-close-btn"
            onClick={() => setShowLyrics(false)}
            title="Fechar Letras"
          >
            <X size={20} />
          </button>
        </div>
      </header>

      {/* Conteúdo Principal com Rolagem das Letras */}
      <main className="lyrics-body custom-scrollbar" ref={scrollContainerRef}>
        <div className="lyrics-content-wrapper">
          {lyrics.length > 0 ? (
            lyrics.map((line, idx) => {
              const isActive = idx === activeIndex;
              const isPast = idx < activeIndex;

              return (
                <p
                  key={idx}
                  ref={isActive ? activeLineRef : null}
                  onClick={lyricsSynced ? () => seekTo(Math.max(0, line.time - offset)) : undefined}
                  className={`lyrics-line ${!lyricsSynced ? "upcoming-line" : isActive ? "active-line" : isPast ? "past-line" : "upcoming-line"}`}
                  title={lyricsSynced ? "Clique para pular para esta estrofe" : undefined}
                >
                  <span className="line-text">{line.text}</span>
                  {isActive && isPlaying && (
                    <span className="singing-indicator">
                      <span className="singing-dot dot-1"></span>
                      <span className="singing-dot dot-2"></span>
                      <span className="singing-dot dot-3"></span>
                    </span>
                  )}
                </p>
              );
            })
          ) : (
            <div className="no-lyrics-state">
              <Music size={48} className="text-gray-500 mb-4 opacity-50" />
              <p>{lyricsLoading ? "Buscando letra..." : currentTrack.id ? "Nenhuma letra disponível para esta faixa." : "Nenhuma faixa em reprodução."}</p>
              {!lyricsLoading && currentTrack.id && <span className="text-sm text-gray-400">Aproveite a melodia instrumental!</span>}
            </div>
          )}
        </div>
      </main>
    </div>
  );
};
