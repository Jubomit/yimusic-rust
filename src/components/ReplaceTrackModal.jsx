import React, { useRef, useState } from "react";
import { X, ArrowLeftRight, Loader2, Search } from "lucide-react";
import { ytm } from "../services/ytm";
import { useYtm, invalidateYtmCache } from "../hooks/useYtm";
import { useModalA11y } from "../hooks/useModalA11y";
import { useToast } from "../context/ToastContext";
import { formatDuration } from "../utils/time";
import { AsyncState, CoverImage } from "./MainViews/shared";
import "../styles/addtoplaylist.css";

const errorText = (e, fallback) =>
  e.needsCookie ? "Entre pela janela do Google para editar playlists" : e.offline ? "Sem conexão com o YouTube Music" : e.message || fallback;

// "Substituir música": busca outra faixa e troca na MESMA posição da playlist (a edição é na conta, então vale também
// no YouTube Music do navegador). track = faixa atual; ctx = { playlistId }
export const ReplaceTrackModal = ({ track, ctx, onClose }) => {
  const { showToast } = useToast();
  const initial = track ? `${track.title} ${track.artist || ""}`.trim() : "";
  const [text, setText] = useState(initial);
  const [query, setQuery] = useState(initial);
  const [busyId, setBusyId] = useState(null);
  // Trava síncrona: dois cliques antes do re-render fariam duas trocas
  const inFlightRef = useRef(false);
  const [duplicateOf, setDuplicateOf] = useState(null); // { track, version, existingTitle }
  const dialogRef = useModalA11y(!!track, onClose);
  const { data, loading, error, reload } = useYtm(track && query ? `search:${query}` : null, () => ytm.search(query));

  if (!track || !ctx?.playlistId) return null;

  const pid = ctx.playlistId;
  const results = (data?.tracks || []).filter((t) => t.id !== track.id);
  const oldSetVideoId = track.setVideoIds?.at(-1);

  const handlePick = async (picked, force = false) => {
    if (busyId || inFlightRef.current) return;
    inFlightRef.current = true;
    setBusyId(picked.id);
    try {
      const r = await ytm.replaceInPlaylist(pid, track.id, oldSetVideoId, picked.id, force);
      invalidateYtmCache(`playlist:${pid}`);
      showToast(`"${track.title}" trocada por "${picked.title}"`, "success", {
        label: "Desfazer",
        onClick: async () => {
          try {
            await ytm.replaceInPlaylist(pid, picked.id, r.newSetVideoId, track.id, true);
          } catch (e) {
            showToast(errorText(e, "Não foi possível desfazer a troca"), "error");
          } finally {
            invalidateYtmCache(`playlist:${pid}`);
          }
        }
      });
      onClose();
    } catch (e) {
      if (e.duplicate) setDuplicateOf({ track: picked, version: e.version, existingTitle: e.existingTitle });
      else {
        invalidateYtmCache(`playlist:${pid}`);
        showToast(errorText(e, "Não foi possível substituir a música"), "error");
      }
    } finally {
      inFlightRef.current = false;
      setBusyId(null);
    }
  };

  const handleSearch = (e) => {
    e.preventDefault();
    const q = text.trim();
    if (q) setQuery(q);
  };

  return (
    <div className="atp-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Substituir música"
        data-no-media-keys
        className="atp-card glass-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="atp-header">
          <div className="atp-header-title">
            <ArrowLeftRight size={18} />
            <h3>Substituir música</h3>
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
            <p>
              {duplicateOf.version ? (
                <>
                  Outra versão de <strong>“{duplicateOf.track.title}”</strong>
                  {duplicateOf.existingTitle ? ` (“${duplicateOf.existingTitle}”)` : ""} já está nesta playlist. Substituir mesmo assim?
                </>
              ) : (
                <>
                  <strong>“{duplicateOf.track.title}”</strong> já está nesta playlist. Substituir mesmo assim?
                </>
              )}
            </p>
            <div className="atp-confirm-actions">
              <button className="am-btn" onClick={() => setDuplicateOf(null)} disabled={!!busyId}>
                Cancelar
              </button>
              <button className="am-btn am-btn-danger-solid" onClick={() => handlePick(duplicateOf.track, true)} disabled={!!busyId}>
                {busyId ? <Loader2 size={14} className="animate-spin" /> : null}
                <span>Substituir</span>
              </button>
            </div>
          </div>
        ) : (
          <>
            <form className="atp-filter" onSubmit={handleSearch} role="search">
              <Search size={14} aria-hidden="true" />
              <input
                autoFocus
                type="text"
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="Buscar a música certa"
                aria-label="Buscar a música para colocar no lugar"
                maxLength={150}
              />
            </form>
            <div className="atp-list custom-scrollbar">
              {loading || error ? (
                <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
              ) : results.length === 0 ? (
                <p className="atp-empty">Nenhuma música encontrada.</p>
              ) : (
                results.map((t) => (
                  <button key={t.id} className="atp-item" onClick={() => handlePick(t)} disabled={!!busyId}>
                    <CoverImage src={t.cover} alt={t.title} className="atp-item-cover" />
                    <span className="atp-item-text">
                      <span className="atp-item-title">{t.title}</span>
                      <span className="atp-track-artist">
                        {t.artist}
                        {t.duration ? ` · ${formatDuration(t.duration)}` : ""}
                      </span>
                    </span>
                    {busyId === t.id ? <Loader2 size={16} className="animate-spin" /> : <ArrowLeftRight size={16} />}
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
