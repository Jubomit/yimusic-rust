import { useRef, useState } from "react";

// Scrub arrastável da linha do tempo (#85): clique = seek imediato (no soltar);
// arrastar = preview do tempo acompanhando o ponteiro + seek ao soltar.
// O ponteiro é capturado no down (setPointerCapture): o arrasto continua recebendo
// move/up mesmo fora da barra. Um único conjunto de handlers para as 3 barras
// (PlayerBar, MiniPlayer e NowPlaying), que antes duplicavam a mesma matemática.
export const useTimelineDrag = ({ duration, onSeek, hoverPreview = false }) => {
  const [dragTime, setDragTime] = useState(null); // tempo em preview (arrasto; hover só com hoverPreview)
  const [isDragging, setIsDragging] = useState(false);
  const draggingRef = useRef(false);
  const previewRef = useRef(null); // último tempo em preview (o seek no soltar usa o valor mais recente)

  // Posição do ponteiro convertida em tempo (0..duration); null quando não dá para calcular
  const timeFromEvent = (e) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (!rect.width || !(duration > 0)) return null;
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    return ratio * duration;
  };

  const handlePointerDown = (e) => {
    const t = timeFromEvent(e);
    if (t === null) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    draggingRef.current = true;
    previewRef.current = t;
    setIsDragging(true);
    setDragTime(t);
  };

  const handlePointerMove = (e) => {
    if (!draggingRef.current && !hoverPreview) return;
    const t = timeFromEvent(e);
    if (t === null) return;
    previewRef.current = t;
    setDragTime(t);
  };

  // Soltar = seek (clique curto ou fim do arrasto); hover segue atualizando o preview
  const handlePointerUp = (e) => {
    if (!draggingRef.current) return;
    draggingRef.current = false;
    setIsDragging(false);
    const t = timeFromEvent(e) ?? previewRef.current;
    previewRef.current = null;
    setDragTime(hoverPreview && t !== null ? t : null);
    if (t !== null) onSeek(t);
  };

  // Gesto interrompido (ex.: toque cancelado): limpa o preview sem pular o áudio
  const handlePointerCancel = () => {
    draggingRef.current = false;
    previewRef.current = null;
    setIsDragging(false);
    setDragTime(null);
  };

  const handlePointerLeave = () => {
    if (draggingRef.current) return; // no arrasto o tooltip segue até o soltar
    previewRef.current = null;
    setDragTime(null);
  };

  return {
    dragTime,
    isDragging,
    bind: {
      onPointerDown: handlePointerDown,
      onPointerMove: handlePointerMove,
      onPointerUp: handlePointerUp,
      onPointerCancel: handlePointerCancel,
      onPointerLeave: handlePointerLeave
    }
  };
};
