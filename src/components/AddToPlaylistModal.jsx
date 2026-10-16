import React, { useState } from "react";
import { X, ListPlus, Loader2, ListMusic } from "lucide-react";
import { ytm } from "../services/ytm";
import { useYtm, invalidateYtmCache } from "../hooks/useYtm";
import { useModalA11y } from "../hooks/useModalA11y";
import { useToast } from "../context/ToastContext";
import { AsyncState, CoverImage } from "./MainViews/shared";
import "../styles/addtoplaylist.css";

export const AddToPlaylistModal = ({ track, onClose }) => {
  const { showToast } = useToast();
  const [busyId, setBusyId] = useState(null);
  const dialogRef = useModalA11y(!!track, onClose);
  const { data, loading, error, reload } = useYtm(track ? "library" : null, () => ytm.library());

  if (!track) return null;

  // Só playlists de usuário (PL...): álbuns, mixes (RD), curtidas (LM) etc. não aceitam faixas
  const playlists = (data?.playlists || []).filter((pl) => pl.kind !== "album" && /^PL/.test(pl.id));

  const handlePick = async (pl) => {
    if (busyId) return;
    setBusyId(pl.id);
    try {
      await ytm.addToPlaylist(pl.id, track.id);
      invalidateYtmCache(`playlist:${pl.id}`);
      showToast(`Adicionada a "${pl.title}"`, "success");
      onClose();
    } catch (e) {
      if (e.needsCookie) showToast("Entre pela janela do Google para editar playlists", "error");
      else if (e.offline) showToast("Sem conexão com o YouTube Music", "error");
      else showToast(`Não foi possível adicionar a "${pl.title}"`, "error");
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="atp-backdrop" onClick={onClose}>
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Adicionar à playlist"
        data-no-media-keys
        className="atp-card glass-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="atp-header">
          <div className="atp-header-title">
            <ListPlus size={18} />
            <h3>Adicionar à playlist</h3>
          </div>
          <button className="queue-close-btn" onClick={onClose} title="Fechar">
            <X size={18} />
          </button>
        </div>

        <div className="atp-track">
          <CoverImage src={track.cover} alt={track.title} className="atp-track-cover" />
          <div className="atp-track-info">
            <span className="atp-track-title">{track.title}</span>
            <span className="atp-track-artist">{track.artist}</span>
          </div>
        </div>

        <div className="atp-list custom-scrollbar">
          {loading || error ? (
            <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
          ) : playlists.length === 0 ? (
            <p className="atp-empty">Nenhuma playlist encontrada na sua biblioteca.</p>
          ) : (
            playlists.map((pl) => (
              <button key={pl.browseId} className="atp-item" onClick={() => handlePick(pl)} disabled={!!busyId}>
                <CoverImage src={pl.cover} alt={pl.title} className="atp-item-cover" />
                <span className="atp-item-title">{pl.title}</span>
                {busyId === pl.id ? <Loader2 size={16} className="animate-spin" /> : <ListMusic size={16} />}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
