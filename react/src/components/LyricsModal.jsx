import React, { useEffect, useRef, useState } from "react";
import { X, Music, Sparkles, Download, Loader2, ALargeSmall } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { usePlaybackTime } from "../context/player/live";
import { useToast } from "../context/ToastContext";
import { CoverImage } from "./MainViews/shared";
import { useModalA11y } from "../hooks/useModalA11y";
import { useLyricsOffset, LYRICS_OFFSET_STEP } from "../context/player/lyricsOffset";
import { downloads, isDownloadsAvailable } from "../services/downloads";

// #14 (Fase 4): limites do tamanho da fonte das letras (pref lyricsFontSize, 12–48 px)
const LYRICS_FONT_MIN = 12;
const LYRICS_FONT_MAX = 48;

export const LyricsModal = () => {
  const {
    currentTrack,
    seekTo,
    isPlaying,
    showLyrics,
    setShowLyrics,
    lyrics,
    lyricsSynced,
    lyricsLoading,
    lyricsFontSize,
    setLyricsFontSize
  } = useAudioPlayer();
  const { showToast } = useToast();
  const playbackTime = usePlaybackTime();
  // Ajuste manual da sincronia (por faixa): a letra usa o tempo deslocado
  const [offset, nudgeOffset, resetOffset] = useLyricsOffset(currentTrack.id);
  const currentTime = playbackTime + offset;
  const activeLineRef = useRef(null);
  const scrollContainerRef = useRef(null);
  // #16 (Fase 4): exportação da letra (.lrc sincronizada / .txt)
  const [exporting, setExporting] = useState(false);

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

  // #16: exporta a letra da faixa atual — sincronizada vira .lrc (com o ajuste manual aplicado
  // nos carimbos), texto simples vira .txt. O main lê do cache em disco (ou busca) e grava.
  const canExport = isDownloadsAvailable() && Boolean(currentTrack.id) && lyrics.length > 0;
  const handleExport = async () => {
    if (!canExport || exporting) return;
    setExporting(true);
    try {
      const res = await downloads.exportLyrics({
        videoId: currentTrack.id,
        title: currentTrack.title,
        artist: currentTrack.artist,
        offset // ajuste manual da sincronia: aplicado nos carimbos na serialização
      });
      if (res?.exported) {
        showToast(`Letra exportada (${res.format === "lrc" ? ".lrc sincronizada" : ".txt"})`, "success");
      }
      // Diálogo cancelado pelo usuário: sem aviso
    } catch (err) {
      showToast(err?.message || "Não foi possível exportar a letra", "error");
    } finally {
      setExporting(false);
    }
  };

  return (
    <div
      ref={dialogRef}
      role="dialog"
      aria-modal="true"
      aria-label="Letras"
      className="lyrics-modal-backdrop animate-fade-in"
      style={{ "--lyrics-font-size": `${lyricsFontSize}px` }}
    >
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
          {/* #14: tamanho da fonte das letras (12–48 px) */}
          {lyrics.length > 0 && (
            <div className="lyrics-fontsize" role="group" aria-label="Tamanho da fonte das letras">
              <ALargeSmall size={15} aria-hidden="true" />
              <input
                type="range"
                min={LYRICS_FONT_MIN}
                max={LYRICS_FONT_MAX}
                step={1}
                value={lyricsFontSize}
                onChange={(e) => setLyricsFontSize(Number(e.target.value))}
                aria-label="Tamanho da fonte das letras"
                aria-valuetext={`${lyricsFontSize} pixels`}
                title={`Tamanho da fonte: ${lyricsFontSize}px`}
              />
              <span className="lyrics-fontsize-value">{lyricsFontSize}</span>
            </div>
          )}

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

          {/* #16: exporta a letra da faixa atual (.lrc sincronizada / .txt) */}
          {canExport && (
            <button
              type="button"
              className="lyrics-export-btn"
              onClick={handleExport}
              disabled={exporting}
              title={lyricsSynced ? "Exportar letra sincronizada (.lrc)" : "Exportar letra (.txt)"}
              aria-label={lyricsSynced ? "Exportar letra sincronizada (.lrc)" : "Exportar letra (.txt)"}
            >
              {exporting ? <Loader2 size={16} className="animate-spin" aria-hidden="true" /> : <Download size={16} aria-hidden="true" />}
            </button>
          )}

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
              <Music size={48} />
              <p>{lyricsLoading ? "Buscando letra..." : currentTrack.id ? "Nenhuma letra disponível para esta faixa." : "Nenhuma faixa em reprodução."}</p>
              {!lyricsLoading && currentTrack.id && <span>Aproveite a melodia instrumental!</span>}
            </div>
          )}
        </div>
      </main>
    </div>
  );
};
