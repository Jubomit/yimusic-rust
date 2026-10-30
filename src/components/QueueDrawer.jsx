import React from "react";
import { X, Play, Trash2, Disc3 } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { ArtistLink, CoverImage, EmptyState } from "./MainViews/shared";
import { useModalA11y } from "../hooks/useModalA11y";
import { useTrackMenu } from "../context/TrackMenuContext";
import { useToast } from "../context/ToastContext";
import { formatDuration } from "../utils/time";
import { pressable } from "../utils/a11y";

export const QueueDrawer = () => {
  const { openTrackMenu } = useTrackMenu();
  const { showToast } = useToast();
  const { 
    showQueue, 
    setShowQueue, 
    queue, 
    currentTrackIndex, 
    currentTrack, 
    playTrack, 
    removeFromQueue,
    restoreQueueItem,
    isPlaying
  } = useAudioPlayer();

  const dialogRef = useModalA11y(showQueue, () => setShowQueue(false));

  if (!showQueue) return null;

  const handleRemoveTrack = (indexToRemove, e) => {
    e.stopPropagation();
    const removed = queue[indexToRemove];
    // Vizinhos de quando saiu: o "Desfazer" só vale se a fila ainda é a mesma (não cola numa fila nova)
    const neighbors = { prevId: queue[indexToRemove - 1]?.id || "", nextId: queue[indexToRemove + 1]?.id || "" };
    removeFromQueue(indexToRemove);
    if (removed)
      showToast("Removida da fila", "info", {
        label: "Desfazer",
        onClick: () => restoreQueueItem(removed, indexToRemove, neighbors)
      });
  };

  return (
    <div className="queue-drawer-backdrop" onClick={() => setShowQueue(false)}>
      <aside ref={dialogRef} role="dialog" aria-modal="true" aria-label="Fila de reprodução" className="queue-drawer glass-panel" onClick={(e) => e.stopPropagation()}>
        <div className="queue-header">
          <div className="queue-header-title">
            <Disc3 size={18} />
            <h3>Fila de Reprodução</h3>
            <span className="queue-count-badge">{queue.length} {queue.length === 1 ? "faixa" : "faixas"}</span>
          </div>

          <button 
            className="queue-close-btn"
            onClick={() => setShowQueue(false)}
            title="Fechar Fila"
          >
            <X size={18} />
          </button>
        </div>

        {/* Faixa Tocando Agora */}
        <div className="queue-now-playing-section">
          <span className="queue-section-label">TOCANDO AGORA</span>
          <div
            className="queue-item current"
            onContextMenu={(e) => openTrackMenu(currentTrack, e)}
          >
            <div className="queue-item-thumb">
              <CoverImage src={currentTrack.cover} alt={currentTrack.title} />
              {isPlaying && (
                <div className="queue-playing-waves">
                  <span></span><span></span><span></span>
                </div>
              )}
            </div>
            <div className="queue-item-info">
              <span className="queue-item-title">{currentTrack.title}</span>
              <ArtistLink track={currentTrack} className="queue-item-artist" />
            </div>
            <span className="queue-item-time">{formatDuration(currentTrack.duration)}</span>
          </div>
        </div>

        {/* Próximas Faixas */}
        <div className="queue-upcoming-section">
          <span className="queue-section-label">A SEGUIR</span>
          <div className="queue-list custom-scrollbar">
            {queue.length <= 1 && <EmptyState icon={Disc3} title="Nada a seguir" text="Toque uma playlist ou use o rádio automático para continuar." />}
            {queue.map((track, idx) => {
              if (idx === currentTrackIndex) return null;
              return (
                <div
                  key={`${track.id}-${idx}`}
                  className="queue-item"
                  {...pressable(() => playTrack(track, queue))}
                  onContextMenu={(e) => openTrackMenu(track, e)}
                >
                  <div className="queue-item-thumb">
                    <CoverImage src={track.cover} alt={track.title} />
                    <button className="queue-play-hover" title="Tocar esta faixa">
                      <Play size={14} fill="currentColor" />
                    </button>
                  </div>
                  <div className="queue-item-info">
                    <span className="queue-item-title">{track.title}</span>
                    <ArtistLink track={track} className="queue-item-artist" />
                  </div>
                  <span className="queue-item-time">{formatDuration(track.duration)}</span>

                  <button
                    className="queue-remove-btn"
                    title="Remover da fila"
                    onClick={(e) => handleRemoveTrack(idx, e)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      </aside>
    </div>
  );
};
