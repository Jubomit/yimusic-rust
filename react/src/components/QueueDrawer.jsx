import React, { useState } from "react";
import {
  X,
  Play,
  Trash2,
  Disc3,
  GripVertical,
  ChevronUp,
  ChevronDown,
  ChevronRight,
  ListPlus,
  Loader2,
  Shuffle
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { ArtistLink, CoverImage, EmptyState } from "./MainViews/shared";
import { useModalA11y } from "../hooks/useModalA11y";
import { useTrackMenu } from "../context/TrackMenuContext";
import { useToast } from "../context/ToastContext";
import { ytm, isYtmAvailable } from "../services/ytm";
import { invalidateYtmCache } from "../hooks/useYtm";
import { formatDuration } from "../utils/time";
import { pressable } from "../utils/a11y";

const MAX_SAVED_QUEUE_TRACKS = 200;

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
    moveQueueItem,
    clearQueue,
    restoreFullQueue,
    shuffleQueue,
    isPlaying
  } = useAudioPlayer();

  const [showPrevious, setShowPrevious] = useState(false);
  const [dragIdx, setDragIdx] = useState(null);
  const [overIdx, setOverIdx] = useState(null);
  const [saveOpen, setSaveOpen] = useState(false);
  const [playlistTitle, setPlaylistTitle] = useState("");
  const [savingPlaylist, setSavingPlaylist] = useState(false);

  const dialogRef = useModalA11y(showQueue, () => setShowQueue(false));

  if (!showQueue) return null;

  const previousEntries = [];
  const upcomingEntries = [];
  queue.forEach((track, idx) => {
    if (idx < currentTrackIndex) previousEntries.push({ track, idx });
    else if (idx > currentTrackIndex) upcomingEntries.push({ track, idx });
  });

  const handleRemoveTrack = (indexToRemove, e) => {
    e.stopPropagation();
    const removed = queue[indexToRemove];
    const neighbors = { prevId: queue[indexToRemove - 1]?.id || "", nextId: queue[indexToRemove + 1]?.id || "" };
    removeFromQueue(indexToRemove);
    if (removed) {
      showToast("Removida da fila", "info", {
        label: "Desfazer",
        onClick: () => restoreQueueItem(removed, indexToRemove, neighbors)
      });
    }
  };

  const handleClearQueue = () => {
    const snapshot = clearQueue();
    if (!snapshot) return;
    showToast("Fila limpa", "info", {
      label: "Desfazer",
      onClick: () => restoreFullQueue(snapshot)
    });
  };

  const openSaveForm = () => {
    if (!saveOpen && !playlistTitle) {
      setPlaylistTitle(`Fila • ${new Date().toLocaleDateString("pt-BR")}`);
    }
    setSaveOpen((v) => !v);
  };

  const handleSaveAsPlaylist = async (e) => {
    e.preventDefault();
    const title = playlistTitle.trim();
    const allIds = queue.map((t) => t.id).filter(Boolean);
    // O main aceita no máximo 200 faixas por playlist nova (electron/ipc-handlers.cjs)
    const ids = allIds.slice(0, MAX_SAVED_QUEUE_TRACKS);
    if (!title || ids.length === 0 || savingPlaylist) return;
    setSavingPlaylist(true);
    try {
      await ytm.createPlaylist(title, ids);
      invalidateYtmCache("library");
      setSaveOpen(false);
      setPlaylistTitle("");
      showToast(
        allIds.length > ids.length
          ? `Playlist “${title}” salva com as primeiras ${ids.length} de ${allIds.length} faixas da fila`
          : `Playlist “${title}” salva na biblioteca!`,
        "success"
      );
    } catch (err) {
      showToast(
        err?.needsCookie
          ? "Reconecte pela janela do Google para salvar playlists na conta"
          : err?.offline
            ? "Sem conexão com o YouTube Music"
            : err?.message || "Não foi possível salvar a fila como playlist",
        "error"
      );
    } finally {
      setSavingPlaylist(false);
    }
  };

  const renderQueueRow = ({ track, idx }, sectionMinIdx, sectionMaxIdx) => {
    const isDragging = dragIdx === idx;
    const isDragOver = overIdx === idx && dragIdx !== null && dragIdx !== idx;
    const canUp = idx > sectionMinIdx;
    const canDown = idx < sectionMaxIdx;

    return (
      <div
        key={`${track.id}-${idx}`}
        className={`queue-item${isDragging ? " is-dragging" : ""}${isDragOver ? " is-drag-over" : ""}`}
        draggable
        onDragStart={(e) => {
          setDragIdx(idx);
          e.dataTransfer.effectAllowed = "move";
          try {
            e.dataTransfer.setData("text/plain", String(idx));
          } catch {}
        }}
        onDragOver={(e) => {
          e.preventDefault();
          e.dataTransfer.dropEffect = "move";
          if (overIdx !== idx) setOverIdx(idx);
        }}
        onDragLeave={() => {
          if (overIdx === idx) setOverIdx(null);
        }}
        onDrop={(e) => {
          e.preventDefault();
          const from = dragIdx !== null ? dragIdx : Number(e.dataTransfer.getData("text/plain"));
          setDragIdx(null);
          setOverIdx(null);
          if (Number.isInteger(from) && from !== idx) moveQueueItem(from, idx);
        }}
        onDragEnd={() => {
          setDragIdx(null);
          setOverIdx(null);
        }}
        {...pressable(() => playTrack(track, queue))}
        onContextMenu={(e) => openTrackMenu(track, e)}
      >
        <span className="queue-grip" aria-hidden="true" title="Arraste para reordenar">
          <GripVertical size={14} />
        </span>
        <div className="queue-item-thumb">
          <CoverImage src={track.cover} alt={track.title} />
          <button type="button" className="queue-play-hover" tabIndex={-1} aria-hidden="true">
            <Play size={14} fill="currentColor" />
          </button>
        </div>
        <div className="queue-item-info">
          <span className="queue-item-title">{track.title}</span>
          <ArtistLink track={track} className="queue-item-artist" />
        </div>
        <span className="queue-item-time">{formatDuration(track.duration)}</span>

        <div className="queue-item-actions" onClick={(e) => e.stopPropagation()}>
          <button
            type="button"
            className="queue-act-btn"
            title="Mover para cima"
            aria-label={`Mover ${track.title} para cima`}
            disabled={!canUp}
            onClick={() => moveQueueItem(idx, idx - 1)}
          >
            <ChevronUp size={14} />
          </button>
          <button
            type="button"
            className="queue-act-btn"
            title="Mover para baixo"
            aria-label={`Mover ${track.title} para baixo`}
            disabled={!canDown}
            onClick={() => moveQueueItem(idx, idx + 1)}
          >
            <ChevronDown size={14} />
          </button>
          <button
            type="button"
            className="queue-act-btn danger"
            title="Remover da fila"
            aria-label={`Remover ${track.title} da fila`}
            onClick={(e) => handleRemoveTrack(idx, e)}
          >
            <Trash2 size={14} />
          </button>
        </div>
      </div>
    );
  };

  return (
    <div className="queue-drawer-backdrop" onClick={() => setShowQueue(false)}>
      <aside
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Fila de reprodução"
        className="queue-drawer glass-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="queue-header">
          <div className="queue-header-title">
            <Disc3 size={18} />
            <h3>Fila de Reprodução</h3>
            <span className="queue-count-badge">
              {queue.length} {queue.length === 1 ? "faixa" : "faixas"}
            </span>
          </div>

          <button
            type="button"
            className="queue-close-btn"
            onClick={() => setShowQueue(false)}
            title="Fechar Fila"
            aria-label="Fechar Fila"
          >
            <X size={18} />
          </button>
        </div>

        {/* Barra de ações rápidas da fila */}
        {queue.length > 0 && (
          <div className="queue-toolbar">
            {isYtmAvailable() && (
              <button
                type="button"
                className={`queue-tool-chip${saveOpen ? " active" : ""}`}
                onClick={openSaveForm}
                aria-expanded={saveOpen}
              >
                <ListPlus size={14} />
                <span>Salvar como playlist</span>
              </button>
            )}
            <button
              type="button"
              className="queue-tool-chip"
              disabled={queue.length <= 1}
              onClick={shuffleQueue}
              title="Embaralha as próximas faixas mantendo a atual no lugar"
            >
              <Shuffle size={14} />
              <span>Embaralhar</span>
            </button>
            <button
              type="button"
              className="queue-tool-chip"
              disabled={queue.length <= 1}
              onClick={handleClearQueue}
              title="Remove todas as outras faixas mantendo a atual"
            >
              <Trash2 size={14} />
              <span>Limpar fila</span>
            </button>
          </div>
        )}

        {saveOpen && (
          <form className="queue-save-form" data-no-media-keys onSubmit={handleSaveAsPlaylist}>
            <input
              type="text"
              value={playlistTitle}
              onChange={(e) => setPlaylistTitle(e.target.value)}
              placeholder="Nome da nova playlist"
              aria-label="Nome da nova playlist"
              maxLength={150}
              autoFocus
            />
            <button
              type="submit"
              className="queue-save-submit"
              disabled={!playlistTitle.trim() || savingPlaylist}
            >
              {savingPlaylist ? <Loader2 size={14} className="animate-spin" /> : "Salvar"}
            </button>
          </form>
        )}

        {/* Faixa Tocando Agora */}
        <div className="queue-now-playing-section">
          <span className="queue-section-label">TOCANDO AGORA</span>
          <div className="queue-item current" onContextMenu={(e) => openTrackMenu(currentTrack, e)}>
            <div className="queue-item-thumb">
              <CoverImage src={currentTrack.cover} alt={currentTrack.title} />
              {isPlaying && (
                <div className="queue-playing-waves">
                  <span></span>
                  <span></span>
                  <span></span>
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

        {/* Próximas Faixas + Histórico anterior da fila */}
        <div className="queue-upcoming-section">
          <div className="queue-upcoming-header">
            <span className="queue-section-label">
              A SEGUIR {upcomingEntries.length > 0 ? `(${upcomingEntries.length})` : ""}
            </span>
            {previousEntries.length > 0 && (
              <button
                type="button"
                className="queue-prev-toggle"
                onClick={() => setShowPrevious((v) => !v)}
                aria-expanded={showPrevious}
              >
                <ChevronRight size={13} className={showPrevious ? "open" : ""} />
                <span>Anteriores ({previousEntries.length})</span>
              </button>
            )}
          </div>

          <div className="queue-list custom-scrollbar">
            {showPrevious && previousEntries.length > 0 && (
              <div className="queue-previous-group">
                <span className="queue-sub-label">JÁ TOCADAS NESTA FILA</span>
                {previousEntries.map((entry) =>
                  renderQueueRow(entry, 0, Math.max(0, currentTrackIndex - 1))
                )}
                <div className="queue-group-divider" />
              </div>
            )}

            {upcomingEntries.length === 0 ? (
              <EmptyState
                icon={Disc3}
                title="Nada a seguir"
                text={
                  previousEntries.length > 0
                    ? "Fim das próximas faixas. Ative o repetir ou o rádio automático."
                    : "Toque uma playlist ou use o rádio automático para continuar."
                }
              />
            ) : (
              upcomingEntries.map((entry) =>
                renderQueueRow(entry, currentTrackIndex + 1, queue.length - 1)
              )
            )}
          </div>
        </div>
      </aside>
    </div>
  );
};
