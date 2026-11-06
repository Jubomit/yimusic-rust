import React, { useRef, useState } from "react";
import { X, ListPlus, Loader2, ListMusic, Plus, Search } from "lucide-react";
import { ytm } from "../services/ytm";
import { useYtm, invalidateYtmCache } from "../hooks/useYtm";
import { useModalA11y } from "../hooks/useModalA11y";
import { useToast } from "../context/ToastContext";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { isUserPlaylist } from "../utils/playlists";
import { normalize } from "../utils/trackFilter";
import { AsyncState, CoverImage } from "./MainViews/shared";
import "../styles/addtoplaylist.css";

const errorText = (e, fallback) =>
  e.needsCookie ? "Entre pela janela do Google para editar playlists" : e.offline ? "Sem conexão com o YouTube Music" : fallback;

export const AddToPlaylistModal = ({ track, onClose }) => {
  const { showToast } = useToast();
  const { isPlaylistPrivate } = useAudioPlayer();
  const [busyId, setBusyId] = useState(null);
  // Trava síncrona: dois envios antes do re-render (duplo clique, Enter repetido) criariam duas playlists/adições
  const inFlightRef = useRef(false);
  // Faixa já está na playlist: pergunta antes de adicionar de novo
  const [duplicateOf, setDuplicateOf] = useState(null);
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [filter, setFilter] = useState("");
  const dialogRef = useModalA11y(!!track, onClose);
  const { data, loading, error, reload } = useYtm(track ? "library" : null, () => ytm.library());

  if (!track) return null;

  // Só playlists de usuário (PL...): álbuns, mixes (RD), curtidas (LM) etc. não aceitam faixas; as ocultas no app ficam fora
  const allPlaylists = (data?.playlists || []).filter((pl) => isUserPlaylist(pl) && !isPlaylistPrivate(pl.id));
  const q = normalize(filter.trim());
  const playlists = q ? allPlaylists.filter((pl) => normalize(pl.title || "").includes(q)) : allPlaylists;

  const handlePick = async (pl, force = false) => {
    if (busyId || inFlightRef.current) return;
    inFlightRef.current = true;
    setBusyId(pl.id);
    try {
      await ytm.addToPlaylist(pl.id, track.id, force);
      invalidateYtmCache(`playlist:${pl.id}`);
      showToast(`Adicionada a "${pl.title}"`, "success");
      onClose();
    } catch (e) {
      if (e.duplicate) setDuplicateOf({ ...pl, version: e.version, existingTitle: e.existingTitle });
      else showToast(errorText(e, `Não foi possível adicionar a "${pl.title}"`), "error");
    } finally {
      inFlightRef.current = false;
      setBusyId(null);
    }
  };

  const handleCreate = async (e) => {
    e.preventDefault();
    const title = newName.trim();
    if (!title || busyId || inFlightRef.current) return;
    inFlightRef.current = true;
    setBusyId("new");
    try {
      await ytm.createPlaylist(title, track.id);
      invalidateYtmCache("library");
      showToast(`Playlist "${title}" criada`, "success");
      onClose();
    } catch (err) {
      showToast(errorText(err, "Não foi possível criar a playlist"), "error");
    } finally {
      inFlightRef.current = false;
      setBusyId(null);
    }
  };

  return (
    <div className="atp-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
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

        {duplicateOf ? (
          <div className="atp-confirm" role="alert">
            {/* Outra versão = a versão "música" e o videoclipe têm ids diferentes, mas o YouTube Music mostra as duas iguais */}
            <p>
              {duplicateOf.version ? (
                <>
                  Outra versão desta música{duplicateOf.existingTitle ? ` (“${duplicateOf.existingTitle}”)` : ""} já está em{" "}
                  <strong>"{duplicateOf.title}"</strong>. Adicionar mesmo assim?
                </>
              ) : (
                <>
                  Esta música já está em <strong>"{duplicateOf.title}"</strong>. Adicionar mesmo assim?
                </>
              )}
            </p>
            <div className="atp-confirm-actions">
              <button className="am-btn" onClick={() => setDuplicateOf(null)} disabled={!!busyId}>
                Cancelar
              </button>
              <button className="am-btn am-btn-danger-solid" onClick={() => handlePick(duplicateOf, true)} disabled={!!busyId}>
                {busyId ? <Loader2 size={14} className="animate-spin" /> : null}
                <span>Adicionar de novo</span>
              </button>
            </div>
          </div>
        ) : (
          <>
            {creating ? (
              <form className="atp-new-form" onSubmit={handleCreate}>
                <input
                  autoFocus
                  type="text"
                  maxLength={150}
                  placeholder="Nome da nova playlist"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  aria-label="Nome da nova playlist"
                />
                <button type="button" className="am-btn" onClick={() => setCreating(false)} disabled={!!busyId}>
                  Cancelar
                </button>
                <button type="submit" className="am-btn am-btn-danger-solid" disabled={!newName.trim() || !!busyId}>
                  {busyId === "new" ? <Loader2 size={14} className="animate-spin" /> : "Criar"}
                </button>
              </form>
            ) : (
              <button className="atp-item atp-new" onClick={() => setCreating(true)} disabled={!!busyId}>
                <span className="atp-item-cover atp-new-icon">
                  <Plus size={18} />
                </span>
                <span className="atp-item-title">Nova playlist</span>
              </button>
            )}
            {allPlaylists.length > 6 && (
              <label className="atp-filter">
                <Search size={14} aria-hidden="true" />
                <input
                  type="text"
                  value={filter}
                  onChange={(e) => setFilter(e.target.value)}
                  placeholder="Buscar playlist"
                  aria-label="Buscar playlist"
                  maxLength={100}
                />
              </label>
            )}
            <div className="atp-list custom-scrollbar">
              {loading || error ? (
                <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
              ) : playlists.length === 0 ? (
                <p className="atp-empty">{q ? "Nenhuma playlist com esse nome." : "Nenhuma playlist encontrada na sua biblioteca."}</p>
              ) : (
                playlists.map((pl) => (
                  <button key={pl.id} className="atp-item" onClick={() => handlePick(pl)} disabled={!!busyId}>
                    <CoverImage src={pl.cover} alt={pl.title} className="atp-item-cover" />
                    <span className="atp-item-title">{pl.title}</span>
                    {busyId === pl.id ? <Loader2 size={16} className="animate-spin" /> : <ListMusic size={16} />}
                  </button>
                ))
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
};
