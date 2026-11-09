import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { SkipForward, ListEnd, ListPlus, ListMinus, ArrowLeftRight, Heart, Link2, ExternalLink, UserRound, Download, Trash2, X, Radio } from "lucide-react"; // [FEATURE:DOWNLOADS]
import { useAudioPlayer, useTrackActions } from "../context/AudioPlayerContext";
// [FEATURE:DOWNLOADS] INÍCIO — Verificação de suporte a downloads offline
import { isDownloadsAvailable } from "../services/downloads";
// [FEATURE:DOWNLOADS] FIM
import { useAddToPlaylist } from "../context/PlaylistPickerContext";
import { useOpenArtist } from "../context/ArtistNavContext";
import { useToast } from "../context/ToastContext";
import { ytm } from "../services/ytm";
import { invalidateYtmCache } from "../hooks/useYtm";
import { copyText } from "./DevErrorLog/copyError";
import "../styles/trackmenu.css";

const EDGE = 8;

const trackUrl = (track) => `https://music.youtube.com/watch?v=${encodeURIComponent(track.id)}`;

const editErrorText = (e, fallback) =>
  e.needsCookie ? "Entre pela janela do Google para editar playlists" : e.offline ? "Sem conexão com o YouTube Music" : fallback;

// Menu de ações de uma faixa (botão ⋯ ou clique direito); aberto por useTrackMenu()
// ctx: { playlistId, editable } quando aberto numa playlist do usuário (habilita "Remover desta playlist")
export const TrackMenu = ({ track, ctx, x, y, flipY = y, onClose }) => {
  // [FEATURE:DOWNLOADS] INÍCIO — Ações e estado de download offline da faixa
  const { playNext, addToQueue, toggleLike, downloadTrack, removeDownload, cancelDownload } = useTrackActions();
  const { isLiked, isDownloaded, isQueued, continueWithRadio } = useAudioPlayer();
  const downloaded = isDownloaded?.(track.id);
  const queued = isQueued?.(track.id);
  // [FEATURE:DOWNLOADS] FIM
  const { openAddToPlaylist, openReplaceTrack } = useAddToPlaylist();
  const openArtist = useOpenArtist();
  // Vários artistas: o primeiro com id (os nomes ficam clicáveis nas linhas)
  const artist = track.artists?.find((a) => a.id);
  const { showToast } = useToast();
  const ref = useRef(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const liked = isLiked(track.id);

  // Cabe na janela: vira para a esquerda/para cima se passaria da borda
  useLayoutEffect(() => {
    const box = ref.current?.getBoundingClientRect();
    if (!box) return;
    const left = Math.max(EDGE, Math.min(x, window.innerWidth - box.width - EDGE));
    const top = y + box.height > window.innerHeight - EDGE ? Math.max(EDGE, flipY - box.height) : y;
    setPos({ left, top });
  }, [x, y, flipY]);

  useEffect(() => {
    const opener = document.activeElement;
    ref.current?.querySelector('[role="menuitem"]')?.focus();

    // `window` em captura roda antes dos modais (que ouvem em `document`): Esc fecha só o menu
    const onKeyDown = (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
        return;
      }
      if (e.key === "Tab") {
        onClose();
        return;
      }
      const items = Array.from(ref.current?.querySelectorAll('[role="menuitem"]') || []);
      if (items.length === 0) return;
      const at = items.indexOf(document.activeElement);
      let next = null;
      if (e.key === "ArrowDown") next = items[(at + 1) % items.length];
      else if (e.key === "ArrowUp") next = items[(at - 1 + items.length) % items.length];
      else if (e.key === "Home") next = items[0];
      else if (e.key === "End") next = items[items.length - 1];
      if (!next) return;
      e.preventDefault();
      e.stopPropagation();
      next.focus();
    };
    const onPointerDown = (e) => {
      if (ref.current && !ref.current.contains(e.target)) onClose();
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    window.addEventListener("scroll", onClose, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("scroll", onClose, true);
      if (opener && typeof opener.focus === "function" && document.body.contains(opener)) opener.focus();
    };
  }, [onClose]);

  const run = (fn) => async () => {
    onClose();
    await fn();
  };

  const handlePlayNext = () => {
    const res = playNext(track);
    if (res === "current") showToast("Essa faixa já está tocando", "info");
    else if (res === "ok") showToast("Toca a seguir", "success");
  };
  const handleAddToQueue = () => {
    const res = addToQueue(track);
    if (res === "current") showToast("Essa faixa já está tocando", "info");
    else if (res === "exists") showToast("Já está na fila", "info");
    else if (res === "ok") showToast("Adicionada à fila", "success");
  };
  const handleCopy = async () => {
    const ok = await copyText(trackUrl(track));
    showToast(ok ? "Link copiado" : "Não foi possível copiar o link", ok ? "success" : "error");
  };
  // Tira a última cópia (a faixa pode estar repetida); "Desfazer" adiciona de novo (vai para o fim da playlist)
  const handleRemove = async () => {
    const pid = ctx.playlistId;
    const refresh = () => invalidateYtmCache(`playlist:${pid}`);
    try {
      await ytm.removeFromPlaylist(pid, track.id, track.setVideoIds?.at(-1));
      refresh();
      showToast(track.copies > 1 ? "Uma cópia removida da playlist" : "Removida da playlist", "info", {
        label: "Desfazer",
        onClick: async () => {
          try {
            await ytm.addToPlaylist(pid, track.id, true);
            refresh();
          } catch (e) {
            showToast(editErrorText(e, "Não foi possível adicionar de volta"), "error");
          }
        }
      });
    } catch (e) {
      refresh();
      showToast(editErrorText(e, e.message || "Não foi possível remover da playlist"), "error");
    }
  };
  const handleOpen = () => {
    const url = trackUrl(track);
    if (window.electronAPI?.openExternal) window.electronAPI.openExternal(url);
    else window.open(url, "_blank", "noopener,noreferrer");
  };

  return (
    <div
      ref={ref}
      className="track-menu"
      role="menu"
      aria-label={`Ações de ${track.title}`}
      data-no-media-keys
      style={{ left: pos.left, top: pos.top }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <button type="button" role="menuitem" onClick={run(handlePlayNext)}>
        <SkipForward size={16} aria-hidden="true" />
        <span>Tocar a seguir</span>
      </button>
      <button type="button" role="menuitem" onClick={run(handleAddToQueue)}>
        <ListEnd size={16} aria-hidden="true" />
        <span>Adicionar à fila</span>
      </button>
      <button type="button" role="menuitem" onClick={run(() => continueWithRadio(track))}>
        <Radio size={16} aria-hidden="true" />
        <span>Iniciar rádio a partir desta faixa</span>
      </button>
      <button type="button" role="menuitem" onClick={run(() => openAddToPlaylist(track))}>
        <ListPlus size={16} aria-hidden="true" />
        <span>Adicionar à playlist</span>
      </button>
      {ctx?.editable && (
        <button type="button" role="menuitem" onClick={run(() => openReplaceTrack(track, ctx))}>
          <ArrowLeftRight size={16} aria-hidden="true" />
          <span>Substituir música…</span>
        </button>
      )}
      {ctx?.editable && (
        <button type="button" role="menuitem" onClick={run(handleRemove)}>
          <ListMinus size={16} aria-hidden="true" />
          <span>{track.copies > 1 ? "Remover uma cópia" : "Remover desta playlist"}</span>
        </button>
      )}
      {artist && (
        <button type="button" role="menuitem" onClick={run(() => openArtist(artist))}>
          <UserRound size={16} aria-hidden="true" />
          <span>Ir para o artista</span>
        </button>
      )}
      <button type="button" role="menuitem" onClick={run(() => toggleLike(track))}>
        <Heart size={16} fill={liked ? "currentColor" : "none"} aria-hidden="true" />
        <span>{liked ? "Remover das curtidas" : "Curtir"}</span>
      </button>
      {/* [FEATURE:DOWNLOADS] INÍCIO — Ação de download offline no menu da faixa */}
      {isDownloadsAvailable() &&
        (downloaded ? (
          <button type="button" role="menuitem" onClick={run(() => removeDownload(track.id, track.title))}>
            <Trash2 size={16} aria-hidden="true" />
            <span>Remover dos downloads</span>
          </button>
        ) : queued ? (
          <button type="button" role="menuitem" onClick={run(() => cancelDownload(track.id))}>
            <X size={16} aria-hidden="true" />
            <span>Cancelar download</span>
          </button>
        ) : (
          <button type="button" role="menuitem" onClick={run(() => downloadTrack(track))}>
            <Download size={16} aria-hidden="true" />
            <span>Baixar para ouvir offline</span>
          </button>
        ))}
      {/* [FEATURE:DOWNLOADS] FIM */}
      <div className="track-menu-sep" role="separator" />
      <button type="button" role="menuitem" onClick={run(handleCopy)}>
        <Link2 size={16} aria-hidden="true" />
        <span>Copiar link</span>
      </button>
      <button type="button" role="menuitem" onClick={run(handleOpen)}>
        <ExternalLink size={16} aria-hidden="true" />
        <span>Abrir no YouTube Music</span>
      </button>
    </div>
  );
};
