import React from "react";
import { X, Play, Trash2, Music, Shuffle, Disc3 } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { CoverImage } from "./MainViews/shared";
import { useModalA11y } from "../hooks/useModalA11y";
import { useAddToPlaylist } from "../context/PlaylistPickerContext";

export const QueueDrawer = () => {
  const { openAddToPlaylist } = useAddToPlaylist();
  const { 
    showQueue, 
    setShowQueue, 
    queue, 
    currentTrackIndex, 
    currentTrack, 
    playTrack, 
    removeFromQueue,
    isPlaying
  } = useAudioPlayer();

  const dialogRef = useModalA11y(showQueue, () => setShowQueue(false));

  if (!showQueue) return null;

  const formatDuration = (secs) => {
    if (!secs) return "";
    const mins = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${mins}:${s < 10 ? "0" : ""}${s}`;
  };

  const handleRemoveTrack = (indexToRemove, e) => {
    e.stopPropagation();
    removeFromQueue(indexToRemove);
  };

  return (
    <div className="queue-drawer-backdrop" onClick={() => setShowQueue(false)}>
      <aside ref={dialogRef} role="dialog" aria-modal="true" aria-label="Fila de reprodução" className="queue-drawer glass-panel" onClick={(e) => e.stopPropagation()}>
        <div className="queue-header">
          <div className="queue-header-title">
            <Disc3 size={18} className="text-red-500 mr-2" />
            <h3>Fila de Reprodução</h3>
            <span className="queue-count-badge">{queue.length} faixas</span>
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
            onContextMenu={(e) => {
              e.preventDefault();
              openAddToPlaylist(currentTrack);
            }}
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
              <span className="queue-item-artist">{currentTrack.artist}</span>
            </div>
            <span className="queue-item-time">{formatDuration(currentTrack.duration)}</span>
          </div>
        </div>

        {/* Próximas Faixas */}
        <div className="queue-upcoming-section">
          <span className="queue-section-label">A SEGUIR</span>
          <div className="queue-list custom-scrollbar">
            {queue.map((track, idx) => {
              if (idx === currentTrackIndex) return null;
              return (
                <div
                  key={`${track.id}-${idx}`}
                  className="queue-item"
                  onClick={() => playTrack(track, queue)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    openAddToPlaylist(track);
                  }}
                >
                  <div className="queue-item-thumb">
                    <CoverImage src={track.cover} alt={track.title} />
                    <button className="queue-play-hover" title="Tocar esta faixa">
                      <Play size={14} fill="currentColor" />
                    </button>
                  </div>
                  <div className="queue-item-info">
                    <span className="queue-item-title">{track.title}</span>
                    <span className="queue-item-artist">{track.artist}</span>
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
