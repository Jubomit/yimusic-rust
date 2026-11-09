import React, { useEffect, useRef, useState } from "react";
import { X, Activity, Maximize2, Minimize2 } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { spectrum } from "../context/player/live";
import { useModalA11y } from "../hooks/useModalA11y";

export const VisualizerOverlay = () => {
  const { showVisualizer, setShowVisualizer, currentTrack } = useAudioPlayer();
  const canvasRef = useRef(null);
  const overlayRef = useRef(null);
  // Tela cheia refletida no botão (o Esc nativo também sai, sem passar por aqui)
  const [isFullscreen, setIsFullscreen] = useState(false);
  // O loop de desenho lê o espectro direto do store e a faixa por ref, sem recriar o efeito
  // (recriar limpava o canvas e piscava)
  const trackRef = useRef(currentTrack);
  useEffect(() => {
    trackRef.current = currentTrack;
  }, [currentTrack]);

  // Botão de tela cheia acompanha o estado real (Esc nativo dispara fullscreenchange)
  useEffect(() => {
    if (!showVisualizer) return undefined;
    const onFullscreenChange = () => setIsFullscreen(Boolean(document.fullscreenElement));
    document.addEventListener("fullscreenchange", onFullscreenChange);
    return () => document.removeEventListener("fullscreenchange", onFullscreenChange);
  }, [showVisualizer]);

  const toggleFullscreen = () => {
    if (document.fullscreenElement) {
      document.exitFullscreen();
      return;
    }
    overlayRef.current?.requestFullscreen?.().catch(() => {
      /* Sem permissão/ Gesture inválida: segue no modo janela */
    });
  };

  useEffect(() => {
    if (!showVisualizer || !canvasRef.current) return;

    const canvas = canvasRef.current;
    const ctx = canvas.getContext("2d");
    let animationId = 0;
    let width = 640;
    let height = 220;
    // Só pede quadro com espectro novo (~30/s) ou redimensionado: um laço a cada quadro (144 Hz) custava
    // ~1 núcleo de GPU tocando e seguia rodando pausado, sem dado novo
    const schedule = () => {
      if (!animationId) animationId = requestAnimationFrame(render);
    };
    const unsub = spectrum.subscribe(schedule);

    // Ajusta o canvas ao container, respeitando devicePixelRatio
    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const dpr = window.devicePixelRatio || 1;
      width = rect.width;
      height = rect.height;
      const w = Math.round(width * dpr);
      const h = Math.round(height * dpr);
      // Reatribuir width/height limpa o canvas: só quando o tamanho mudou
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      schedule();
    };
    const render = () => {
      animationId = 0;
      ctx.clearRect(0, 0, width, height);
      const frequencyData = spectrum.get();
      const currentTrack = trackRef.current;

      // Desenhar espectro de frequências
      const barCount = 32;
      const barWidth = (width / barCount) * 0.7;
      const spacing = (width / barCount) * 0.3;

      for (let i = 0; i < barCount; i++) {
        // Obter valor de magnitude ou simular um mínimo se pausado
        const value = frequencyData[i] || 0;
        const percent = value / 255;
        const barHeight = Math.max(6, percent * (height - 60));

        const x = i * (barWidth + spacing) + spacing / 2;
        const y = height - barHeight - 20;

        // Gradiente vibrante baseado na cor da faixa
        const gradient = ctx.createLinearGradient(0, y, 0, height);
        gradient.addColorStop(0, currentTrack.color || "#ff0055");
        gradient.addColorStop(1, currentTrack.secondaryColor || "#ffaa00");

        ctx.fillStyle = gradient;
        ctx.beginPath();
        // Barra com cantos arredondados no topo
        ctx.roundRect(x, y, barWidth, barHeight, [4, 4, 0, 0]);
        ctx.fill();

        // Ponto de pico brilhante no topo de cada barra
        ctx.fillStyle = "#ffffff";
        ctx.beginPath();
        ctx.arc(x + barWidth / 2, y - 4, 2.5, 0, Math.PI * 2);
        ctx.fill();
      }
    };

    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    schedule();

    return () => {
      cancelAnimationFrame(animationId);
      observer.disconnect();
      unsub();
    };
  }, [showVisualizer]);

  // Em tela cheia o Esc nativo só sai dela: não fechar o overlay junto
  const dialogRef = useModalA11y(showVisualizer, () => {
    if (document.fullscreenElement) return;
    setShowVisualizer(false);
  });

  if (!showVisualizer) return null;

  return (
    <div ref={overlayRef} className="visualizer-overlay-modal animate-fade-in" onClick={() => setShowVisualizer(false)}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="Visualizador de espectro" className="visualizer-card glass-panel" onClick={(e) => e.stopPropagation()}>
        <div className="visualizer-header">
          <div className="visualizer-title">
            <Activity size={18} />
            <span>Espectro de Frequência em Tempo Real</span>
          </div>
          <div className="visualizer-header-actions">
            <button
              className="visualizer-close-btn"
              aria-label={isFullscreen ? "Sair da tela cheia" : "Visualizador em tela cheia"}
              title={isFullscreen ? "Sair da tela cheia (Esc)" : "Tela cheia"}
              onClick={toggleFullscreen}
            >
              {isFullscreen ? <Minimize2 size={18} /> : <Maximize2 size={18} />}
            </button>
            <button
              className="visualizer-close-btn"
              aria-label="Fechar visualizador"
              title="Fechar"
              onClick={() => setShowVisualizer(false)}
            >
              <X size={18} />
            </button>
          </div>
        </div>

        <div className="visualizer-canvas-wrap">
          {/* Capa desfocada atrás das barras: <img> estático (composição única) em vez de
              ctx.filter por quadro — o blur redesenhado a ~30 fps custava GPU. Sem canvas
              para a capa, não há taint nem crossOrigin (i.ytimg.com e yimusic-media://). */}
          {currentTrack.cover && (
            <img className="visualizer-bg-cover" src={currentTrack.cover} alt="" aria-hidden="true" />
          )}
          <canvas
            ref={canvasRef}
            className="visualizer-canvas"
          />
        </div>

        <div className="visualizer-footer">
          <div className="track-pill">
            <span className="pill-dot"></span>
            <span>{currentTrack.title} — {currentTrack.artist}</span>
          </div>
          <span className="visualizer-hint">Processamento FFT Web Audio a 30 FPS</span>
        </div>
      </div>
    </div>
  );
};
