import React, { useMemo, useRef, useState } from "react";
import {
  Play,
  Shuffle,
  Clock,
  Lock,
  Unlock,
  SearchX,
  CopyMinus,
  Loader2,
  Pencil,
  Trash2,
  BookmarkPlus,
  BookmarkCheck,
  Download,
  Upload,
  // [FEATURE:DOWNLOADS] INÍCIO — Ícones de download em lote
  DownloadCloud,
  Check
  // [FEATURE:DOWNLOADS] FIM
} from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useToast } from "../../context/ToastContext";
import { ytm } from "../../services/ytm";
import { useYtm, invalidateYtmCache, dropYtmCache } from "../../hooks/useYtm";
import { AsyncState, ArtistLink, CoverImage, EmptyState, MosaicCover, TrackToolbar, VirtualTrackList } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { filterTracks, sortTracks } from "../../utils/trackFilter";
// Import/export da playlist em arquivo (#38)
import { downloadText, parseJSON, parseM3U, safeFileName, toM3U, toJSON } from "../../utils/playlistIO";
// Cor de destaque do hero extraída da capa (#43)
import { useHeroAccent } from "../../hooks/useHeroAccent";
// [FEATURE:DOWNLOADS] INÍCIO — Suporte a download em lote de playlists e álbuns
import { isDownloadsAvailable } from "../../services/downloads";
// [FEATURE:DOWNLOADS] FIM

export const PlaylistDetailView = ({ playlist, onPlaylistUpdated, onPlaylistDeleted }) => {
  const { playTrack, isPlaylistPrivate, togglePrivatePlaylist, downloadTracks, downloadedSet, queuedSet, isPlaylistSaved, saveCommunityPlaylist, removeSavedPlaylist } = useAudioPlayer(); // [FEATURE:DOWNLOADS]
  const { showToast } = useToast();

  const isAlbum = playlist?.kind === "album";
  const { data, loading, error, reload } = useYtm(
    playlist ? `${isAlbum ? "album" : "playlist"}:${isAlbum ? playlist.browseId : playlist.id}` : null,
    () => (isAlbum ? ytm.album(playlist.browseId) : ytm.playlist(playlist.id))
  );

  const [query, setQuery] = useState("");
  // "Remover repetidas": idle | confirm | busy
  const [dedupeState, setDedupeState] = useState("idle");
  // Edição de título/descrição: boolean + campos locais
  const [editOpen, setEditOpen] = useState(false);
  const [editTitle, setEditTitle] = useState("");
  const [editDesc, setEditDesc] = useState("");
  const [editSaving, setEditSaving] = useState(false);
  // Exclusão de playlist: idle | confirm | busy
  const [deleteState, setDeleteState] = useState("idle");
  const [sort, setSort] = useState("default");

  const tracks = useMemo(() => data?.tracks || [], [data]);
  const visibleTracks = useMemo(
    () => sortTracks(filterTracks(tracks, query), sort),
    [tracks, query, sort]
  );
  const playlistId = data?.id || playlist?.id;
  const editable = !isAlbum && !!data?.editable;
  // #44: o álbum não traz `artists` no topo (o main só usa no fallback das faixas,
  // com o id do canal do strapline) — deriva do 1º trecho de faixa com id de canal
  const albumArtists = useMemo(() => {
    if (!isAlbum) return null;
    if (data?.artists?.length) return data.artists;
    const withId = (data?.tracks || []).find((t) => t.artists?.some((a) => a.id));
    return withId?.artists?.length ? withId.artists : null;
  }, [isAlbum, data]);
  // #43: capa para o gradiente/blurred do hero — lida antes do early-return (regra dos hooks)
  const heroCover = data?.cover || playlist?.cover;
  const heroAccent = useHeroAccent(heroCover);
  // Importar playlist de arquivo (.m3u8/.json): input escondido + estado do botão
  const fileInputRef = useRef(null);
  const [importing, setImporting] = useState(false);

  const handleExport = (format) => {
    if (!tracks.length) return;
    if (format === "json") {
      downloadText(safeFileName(title, "json"), JSON.stringify(toJSON(tracks, title), null, 2), "application/json");
    } else {
      downloadText(safeFileName(title, "m3u8"), toM3U(tracks, title), "audio/x-mpegurl");
    }
    showToast(`Lista exportada (${tracks.length} músicas)`, "success");
  };

  const handleImportFile = async (e) => {
    const file = e.target.files?.[0];
    e.target.value = ""; // permite escolher o mesmo arquivo de novo
    if (!file || importing) return;
    let parsed;
    try {
      const text = await file.text();
      // Detecção pelo conteúdo (tolerante à extensão): objeto/array = JSON, senão M3U
      parsed = /^\s*[[{]/.test(text) ? parseJSON(text) : parseM3U(text);
    } catch {
      showToast("Arquivo inválido: não foi possível ler como .m3u8 nem .json", "error");
      return;
    }
    if (!parsed.ids.length) {
      showToast("Nenhuma música reconhecida no arquivo", "error");
      return;
    }
    setImporting(true);
    try {
      const newTitle = parsed.title || `${title} (importada)`;
      const created = await ytm.createPlaylist(newTitle, parsed.ids);
      invalidateYtmCache("library");
      showToast(`Playlist “${created?.title || newTitle}” criada com ${parsed.ids.length} músicas`, "success");
    } catch (err) {
      showToast(
        err?.needsCookie
          ? "Criar playlist exige conta conectada: reconecte pela janela do Google"
          : err?.offline
            ? "Sem conexão com o YouTube Music"
            : err?.message || "Não foi possível importar a playlist",
        "error"
      );
    } finally {
      setImporting(false);
    }
  };

  const menuCtx = useMemo(
    () => (editable && playlistId ? { playlistId, editable: true } : undefined),
    [editable, playlistId]
  );
  const duplicates = editable ? data?.duplicates || 0 : 0;

  // Playlist de outra pessoa: salva/remove a referência local na Biblioteca ("Salvas da comunidade")
  const savedCommunity = !isAlbum && isPlaylistSaved(playlistId);
  const handleToggleSaved = () => {
    if (savedCommunity) {
      removeSavedPlaylist(playlistId);
      showToast("Removida das salvas da comunidade", "info");
    } else {
      saveCommunityPlaylist({
        id: playlist.id,
        kind: "playlist",
        title,
        subtitle: playlist.subtitle || "",
        cover
      });
      showToast("Salva na biblioteca: Playlists da comunidade", "success");
    }
  };
  // [FEATURE:DOWNLOADS] INÍCIO — Estado de download offline das faixas visíveis
  const allDownloaded = visibleTracks.length > 0 && visibleTracks.every((t) => downloadedSet?.has(t.id));
  const someQueued = visibleTracks.some((t) => queuedSet?.has(t.id));
  // [FEATURE:DOWNLOADS] FIM

  if (!playlist) return null;

  const title = data?.name || playlist.title;
  const cover = data?.cover || playlist.cover;
  const rawDescription = data?.description ?? "";
  const description = rawDescription || (!editable ? playlist.subtitle : "");

  const openEditPanel = () => {
    setDeleteState("idle");
    setEditTitle(title || "");
    setEditDesc(rawDescription || "");
    setEditOpen((v) => !v);
  };

  const handleSaveEdit = async (e) => {
    e.preventDefault();
    const nextTitle = editTitle.trim();
    const nextDesc = editDesc.trim();
    if (!nextTitle || editSaving) return;
    setEditSaving(true);
    try {
      await ytm.updatePlaylist(playlistId, { title: nextTitle, description: nextDesc });
      invalidateYtmCache(`playlist:${playlist.id}`);
      invalidateYtmCache("library");
      onPlaylistUpdated?.({ ...playlist, title: nextTitle });
      setEditOpen(false);
      showToast("Playlist atualizada", "success");
    } catch (err) {
      showToast(
        err?.needsCookie
          ? "Reconecte pela janela do Google para editar playlists"
          : err?.offline
            ? "Sem conexão com o YouTube Music"
            : err?.message || "Não foi possível atualizar a playlist",
        "error"
      );
    } finally {
      setEditSaving(false);
    }
  };

  const handleDeletePlaylist = async () => {
    if (deleteState === "busy") return;
    setDeleteState("busy");
    try {
      await ytm.deletePlaylist(playlistId);
      dropYtmCache(`playlist:${playlist.id}`);
      invalidateYtmCache("library");
      showToast(`Playlist “${title}” excluída`, "info");
      onPlaylistDeleted?.(playlist.id);
    } catch (err) {
      setDeleteState("idle");
      showToast(
        err?.needsCookie
          ? "Reconecte pela janela do Google para excluir playlists"
          : err?.offline
            ? "Sem conexão com o YouTube Music"
            : err?.message || "Não foi possível excluir a playlist",
        "error"
      );
    }
  };

  const removeDuplicates = async () => {
    setDedupeState("busy");
    try {
      const { removed } = await ytm.removeDuplicates(playlistId);
      showToast(
        removed
          ? `${removed} cópia${removed > 1 ? "s" : ""} repetida${removed > 1 ? "s" : ""} removida${removed > 1 ? "s" : ""}`
          : "Nenhuma repetida",
        "success"
      );
    } catch (e) {
      showToast(
        e.offline ? "Sem conexão com o YouTube Music" : "Não foi possível remover as repetidas",
        "error"
      );
    } finally {
      setDedupeState("idle");
      invalidateYtmCache(`playlist:${playlist.id}`);
    }
  };

  return (
    <div
      className="playlist-detail-view animate-fade-in"
      style={{
        ...(heroAccent ? { "--hero-accent": heroAccent } : null),
        ...(heroCover ? { "--hero-cover": `url("${heroCover}")` } : null),
      }}
    >
      <div className="playlist-detail-hero">
        <div className="detail-cover-box">
          {cover ? (
            <CoverImage src={cover} alt={title} />
          ) : (
            // Sem capa própria: mosaico 2×2 com as capas das faixas (#39)
            tracks.length > 1 && <MosaicCover tracks={tracks} alt={title} />
          )}
        </div>
        <div className="detail-meta">
          <span className="detail-type">{isAlbum ? "ÁLBUM" : "PLAYLIST"}</span>
          {isAlbum && albumArtists && (
            <ArtistLink
              track={{ artist: albumArtists.map((a) => a.name).join(", "), artists: albumArtists }}
              className="detail-artist-link"
            />
          )}
          <h1 className="detail-title">{title}</h1>
          {description && <p className="detail-desc">{description}</p>}
          <div className="detail-stats">
            <span>YouTube Music{tracks.length ? ` • ${tracks.length} músicas` : ""}</span>
            {duplicates > 0 && (
              <span className="detail-duplicates">
                {" "}
                • {duplicates} repetida{duplicates > 1 ? "s" : ""}
              </span>
            )}
          </div>

          <div className="detail-actions-row">
            {visibleTracks.length > 0 && (
              <>
                <button
                  type="button"
                  className="hero-play-btn"
                  onClick={() => playTrack(visibleTracks[0], visibleTracks)}
                >
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir</span>
                </button>
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={() => {
                    const shuffled = shuffleList(visibleTracks);
                    playTrack(shuffled[0], shuffled);
                  }}
                >
                  <Shuffle size={18} />
                  <span>Aleatório</span>
                </button>
              </>
            )}
            {/* [FEATURE:DOWNLOADS] INÍCIO — Botão para baixar playlist/álbum inteiro offline */}
            {isDownloadsAvailable() && visibleTracks.length > 0 && (
              <button
                type="button"
                className={`hero-shuffle-btn ${allDownloaded ? "is-downloaded" : ""}`}
                onClick={() => downloadTracks(visibleTracks, `“${title}”`)}
                title={allDownloaded ? "Todas as músicas desta lista já estão baixadas" : "Baixar músicas para ouvir offline"}
              >
                {allDownloaded ? (
                  <Check size={18} />
                ) : someQueued ? (
                  <Loader2 size={18} className="animate-spin" />
                ) : (
                  <DownloadCloud size={18} />
                )}
                <span>{allDownloaded ? "Baixada" : someQueued ? "Baixando…" : "Baixar"}</span>
              </button>
            )}
            {/* [FEATURE:DOWNLOADS] FIM */}
            {/* Playlist de outra pessoa: salvar como "Salva da comunidade" na Biblioteca */}
            {!editable && !isAlbum && !savedCommunity && playlist.id !== "LM" && (
              <button
                type="button"
                className="hero-shuffle-btn"
                onClick={() =>
                  showToast(
                    togglePrivatePlaylist(playlist.id)
                      ? "Playlist privada: oculta no app"
                      : "Playlist visível novamente",
                    "success"
                  )
                }
              >
                {isPlaylistPrivate(playlist.id) ? <Unlock size={18} /> : <Lock size={18} />}
                <span>{isPlaylistPrivate(playlist.id) ? "Tornar visível" : "Privar"}</span>
              </button>
            )}
            {/* Playlist de outra pessoa: salvar como "Salva da comunidade" na Biblioteca */}
            {!editable && !isAlbum && playlist.id !== "LM" && (
              <button type="button" className="hero-shuffle-btn" onClick={handleToggleSaved}>
                {savedCommunity ? <BookmarkCheck size={18} /> : <BookmarkPlus size={18} />}
                <span>{savedCommunity ? "Salva da comunidade" : "Salvar na biblioteca"}</span>
              </button>
            )}
            {editable && (
              <>
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={openEditPanel}
                  aria-expanded={editOpen}
                >
                  <Pencil size={16} />
                  <span>Editar</span>
                </button>
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={() => {
                    setEditOpen(false);
                    setDeleteState((s) => (s === "confirm" ? "idle" : "confirm"));
                  }}
                >
                  <Trash2 size={16} />
                  <span>Excluir</span>
                </button>
                {/* [FEATURE:DOWNLOADS] INÍCIO — Exportar a lista da playlist em arquivo */}
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={() => handleExport("m3u8")}
                  title="Baixar a lista em formato M3U (.m3u8)"
                  disabled={tracks.length === 0}
                >
                  <Download size={16} />
                  <span>Exportar .m3u8</span>
                </button>
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={() => handleExport("json")}
                  title="Baixar a lista em formato JSON (.json)"
                  disabled={tracks.length === 0}
                >
                  <Download size={16} />
                  <span>Exportar .json</span>
                </button>
                {/* Importar playlist de arquivo: cria uma nova na conta (exige cookie) */}
                <button
                  type="button"
                  className="hero-shuffle-btn"
                  onClick={() => fileInputRef.current?.click()}
                  disabled={importing}
                >
                  {importing ? <Loader2 size={16} className="animate-spin" /> : <Upload size={16} />}
                  <span>Importar</span>
                </button>
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".m3u8,.m3u,.json,audio/x-mpegurl,application/json"
                  style={{ display: "none" }}
                  onChange={handleImportFile}
                  aria-hidden="true"
                  tabIndex={-1}
                />
                {/* [FEATURE:DOWNLOADS] FIM */}
              </>
            )}
          </div>

          {editable && editOpen && (
            <form className="playlist-edit-form" data-no-media-keys onSubmit={handleSaveEdit}>
              <input
                type="text"
                value={editTitle}
                onChange={(e) => setEditTitle(e.target.value)}
                placeholder="Nome da playlist"
                aria-label="Nome da playlist"
                maxLength={150}
                autoFocus
              />
              <textarea
                rows={2}
                value={editDesc}
                onChange={(e) => setEditDesc(e.target.value)}
                placeholder="Descrição da playlist (opcional)"
                aria-label="Descrição da playlist"
                maxLength={1000}
              />
              <div className="playlist-edit-actions">
                <button
                  type="button"
                  className="am-btn"
                  disabled={editSaving}
                  onClick={() => setEditOpen(false)}
                >
                  Cancelar
                </button>
                <button
                  type="submit"
                  className="am-btn am-btn-primary"
                  disabled={!editTitle.trim() || editSaving}
                >
                  {editSaving ? <Loader2 size={14} className="animate-spin" /> : null}
                  <span>Salvar alterações</span>
                </button>
              </div>
            </form>
          )}

          {editable && deleteState !== "idle" && (
            <div className="detail-dedupe-confirm" role="alert">
              <span>
                Excluir permanentemente “{title}” da sua conta do YouTube Music?
              </span>
              <button
                type="button"
                className="am-btn"
                onClick={() => setDeleteState("idle")}
                disabled={deleteState === "busy"}
              >
                Cancelar
              </button>
              <button
                type="button"
                className="am-btn am-btn-danger-solid"
                onClick={handleDeletePlaylist}
                disabled={deleteState === "busy"}
              >
                {deleteState === "busy" ? <Loader2 size={14} className="animate-spin" /> : null}
                <span>Excluir playlist</span>
              </button>
            </div>
          )}

          {duplicates > 0 &&
            (dedupeState === "idle" ? (
              <button className="detail-dedupe-btn" onClick={() => setDedupeState("confirm")}>
                <CopyMinus size={16} />
                <span>Remover repetidas ({duplicates})</span>
              </button>
            ) : (
              <div className="detail-dedupe-confirm" role="alert">
                <span>
                  Fica 1 cópia de cada música. Remover {duplicates} no YouTube Music?
                </span>
                <button
                  className="am-btn"
                  onClick={() => setDedupeState("idle")}
                  disabled={dedupeState === "busy"}
                >
                  Cancelar
                </button>
                <button
                  className="am-btn am-btn-danger-solid"
                  onClick={removeDuplicates}
                  disabled={dedupeState === "busy"}
                >
                  {dedupeState === "busy" ? <Loader2 size={14} className="animate-spin" /> : null}
                  <span>Remover</span>
                </button>
              </div>
            ))}
        </div>
      </div>

      <div className="tracks-table-container">
        <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
        {!loading && !error && data && tracks.length === 0 && (
          <EmptyState title="Playlist vazia" text="Nenhuma música nesta playlist ainda." />
        )}
        {tracks.length > 0 && (
          <TrackToolbar
            query={query}
            onQuery={setQuery}
            sort={sort}
            onSort={setSort}
            shown={visibleTracks.length}
            total={tracks.length}
          />
        )}
        {tracks.length > 0 && visibleTracks.length === 0 && (
          <div className="empty-state-box">
            <SearchX size={48} className="empty-icon" />
            <h3>Nenhuma música encontrada</h3>
            <p>Nada em “{query.trim()}”. Tente outro título, artista ou álbum.</p>
          </div>
        )}
        {visibleTracks.length > 0 && (
          <div className="top-tracks-table">
            <div className="tracks-table-header">
              <span className="th-num">#</span>
              <span className="th-cover"></span>
              <span className="th-title">TÍTULO</span>
              <span className="th-album">ÁLBUM</span>
              <span className="th-time">
                <Clock size={15} />
              </span>
              <span className="th-action"></span>
            </div>
            <VirtualTrackList
              tracks={visibleTracks}
              queue={visibleTracks}
              menuCtx={menuCtx}
            />
          </div>
        )}
      </div>
    </div>
  );
};
