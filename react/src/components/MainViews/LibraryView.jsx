import React, { useEffect, useMemo, useRef, useState } from "react";
import { Heart, Play, DownloadCloud, Clock, Eye, EyeOff, ListMusic, Search, X, Users, Bookmark } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, EmptyState, TrackCard, PlaylistCard } from "./shared";
import { pressable } from "../../utils/a11y";
import { isSystemPlaylist } from "../../utils/playlists";
import { normalize } from "../../utils/trackFilter";
// [FEATURE:DOWNLOADS] INÍCIO — Formatação de tamanho em disco para o card Downloads Offline
import { formatBytes } from "../../services/downloads";
// [FEATURE:DOWNLOADS] FIM

export const LibraryView = ({ onSelectPlaylist, setActiveTab }) => {
  const {
    likedTrackIds,
    likedSet,
    likesLoading,
    history,
    playTrack,
    likedTracksData,
    isPlaylistPrivate,
    savedCommunityPlaylists,
    removeSavedPlaylist,
    // [FEATURE:DOWNLOADS] INÍCIO — Dados dos downloads offline para o atalho da Biblioteca
    downloadedTracks,
    downloadsTotalBytes,
    downloadsLoading
    // [FEATURE:DOWNLOADS] FIM
  } = useAudioPlayer();
  const [showPrivate, setShowPrivate] = useState(false);
  const [query, setQuery] = useState("");
  // A digitação fica em searchText; o filtro (normalize/filter) roda 200ms depois de parar de digitar
  const [searchText, setSearchText] = useState("");
  const queryTimer = useRef(null);
  const setSearchDebounced = (value) => {
    setSearchText(value);
    clearTimeout(queryTimer.current);
    if (value === "") {
      setQuery("");
      return;
    }
    queryTimer.current = setTimeout(() => setQuery(value), 200);
  };
  useEffect(() => () => clearTimeout(queryTimer.current), []);
  const [sortAz, setSortAz] = useState(false);
  const [showAllRecent, setShowAllRecent] = useState(false);
  const { data, loading, error, reload } = useYtm("library", () => ytm.library());
  // Curtidas (LM) e Episódios (SE) têm card/entrada própria: não repetir na grade
  const allPlaylists = (data?.playlists || []).filter((pl) => !isSystemPlaylist(pl));
  const privateCount = allPlaylists.filter((pl) => isPlaylistPrivate(pl.id)).length;
  const visible = showPrivate ? allPlaylists : allPlaylists.filter((pl) => !isPlaylistPrivate(pl.id));
  const q = normalize(query.trim());
  const filtered = q ? visible.filter((pl) => normalize(pl.title || "").includes(q)) : visible;
  const playlists = sortAz
    ? [...filtered].sort((a, b) => (a.title || "").localeCompare(b.title || "", "pt-BR"))
    : filtered;
  // useMemo: rebuild a cada render (cada tecla do filtro, cada like) sem isso.
  const likedTracks = useMemo(
    () => Object.values(likedTracksData).filter((t) => likedSet.has(t.id)),
    [likedTracksData, likedSet]
  );

  return (
    <div className="library-view animate-fade-in">
      <div className="section-header">
        <div>
          <span className="section-subtitle">SUA COLEÇÃO PESSOAL</span>
          <h1 className="section-title">Biblioteca</h1>
        </div>
      </div>

      <div className="library-quick-cards">
        <div className="lib-card liked-gradient" {...pressable(() => setActiveTab("liked"))}>
          <div className="lib-card-icon">
            <Heart size={32} fill="#ffffff" />
          </div>
          <div className="lib-card-info">
            <h2>Músicas Curtidas</h2>
            <p>{likesLoading ? "Carregando…" : `${likedTrackIds.length} faixas salvas`}</p>
          </div>
          <button
            className="lib-play-hover"
            onClick={async (e) => {
              e.stopPropagation();
              try {
                const liked = await ytm.liked();
                const tracks = (liked?.tracks || []).filter(
                  (t) => likedSet.has(t.id) || !likedTrackIds.length
                );
                if (tracks.length > 0) return playTrack(tracks[0], tracks);
              } catch {
                /* usa as locais */
              }
              if (likedTracks.length > 0) playTrack(likedTracks[0], likedTracks);
              else setActiveTab("liked");
            }}
          >
            <Play size={20} fill="currentColor" />
          </button>
        </div>

        {/* [FEATURE:SAVED] INÍCIO — Card de acesso rápido às playlists salvas (favoritas) */}
        <div
          className="lib-card saved-gradient"
          {...pressable(() => {
            const el = document.getElementById("saved-playlists-section");
            el?.scrollIntoView({ behavior: "smooth", block: "start" });
          })}
        >
          <div className="lib-card-icon">
            <Bookmark size={32} />
          </div>
          <div className="lib-card-info">
            <h2>Playlists Salvas</h2>
            <p>
              {savedCommunityPlaylists.length === 0
                ? "Nenhuma playlist salva"
                : `${savedCommunityPlaylists.length} ${savedCommunityPlaylists.length === 1 ? "playlist salva" : "playlists salvas"}`}
            </p>
          </div>
          {savedCommunityPlaylists.length > 0 && (
            <button
              type="button"
              className="lib-play-hover"
              aria-label="Reproduzir primeira playlist salva"
              onClick={async (e) => {
                e.stopPropagation();
                const first = savedCommunityPlaylists[0];
                try {
                  const data = await ytm.playlist(first.id);
                  const tracks = data?.tracks || [];
                  if (tracks.length > 0) return playTrack(tracks[0], tracks);
                } catch {
                  /* fallback: abre a playlist */
                }
                onSelectPlaylist(first);
              }}
            >
              <Play size={20} fill="currentColor" />
            </button>
          )}
        </div>
        {/* [FEATURE:SAVED] FIM */}

        {/* [FEATURE:DOWNLOADS] INÍCIO — Card de acesso rápido aos Downloads Offline */}
        <div className="lib-card downloads-gradient" {...pressable(() => setActiveTab("downloads"))}>
          <div className="lib-card-icon">
            <DownloadCloud size={32} />
          </div>
          <div className="lib-card-info">
            <h2>Downloads Offline</h2>
            <p>
              {downloadsLoading
                ? "Carregando…"
                : downloadedTracks?.length > 0
                  ? `${downloadedTracks.length} ${downloadedTracks.length === 1 ? "faixa" : "faixas"} • ${formatBytes(downloadsTotalBytes)}`
                  : "0 faixas salvas"}
            </p>
          </div>
          <button
            type="button"
            className="lib-play-hover"
            aria-label="Reproduzir downloads offline"
            onClick={(e) => {
              e.stopPropagation();
              if (downloadedTracks?.length > 0) playTrack(downloadedTracks[0], downloadedTracks);
              else setActiveTab("downloads");
            }}
          >
            <Play size={20} fill="currentColor" />
          </button>
        </div>
        {/* [FEATURE:DOWNLOADS] FIM */}
      </div>

      {history.length > 0 && (
        <section className="content-section">
          <div className="section-header">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Clock size={18} />
              <h2 className="section-title">Tocadas Recentemente</h2>
            </div>
            {history.length > 4 && (
              <button
                type="button"
                className="search-tag-chip"
                onClick={() => setShowAllRecent((v) => !v)}
                aria-expanded={showAllRecent}
              >
                {showAllRecent ? "Ver menos" : `Mostrar (${history.length})`}
              </button>
            )}
          </div>
          <div className="quick-picks-grid">
            {history.slice(0, showAllRecent ? history.length : 4).map((track) => (
              <TrackCard key={`hist-${track.id}`} track={track} queue={history} />
            ))}
          </div>
        </section>
      )}

      <section className="content-section">
        <div className="section-header">
          <h2 className="section-title">Playlists Criadas e Salvas</h2>
          {privateCount > 0 && (
            <button
              type="button"
              className="hero-shuffle-btn"
              onClick={() => setShowPrivate((v) => !v)}
              aria-pressed={showPrivate}
            >
              {showPrivate ? <EyeOff size={16} /> : <Eye size={16} />}
              <span>{showPrivate ? "Ocultar privadas" : `Mostrar privadas (${privateCount})`}</span>
            </button>
          )}
        </div>
        {allPlaylists.length > 1 && (
          <div className="tracks-toolbar">
            <div className="tracks-search">
              <Search size={16} aria-hidden="true" />
              <input
                type="text"
                value={searchText}
                onChange={(e) => setSearchDebounced(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && searchText && (e.stopPropagation(), setSearchDebounced(""))}
                placeholder="Buscar playlists e álbuns"
                aria-label="Buscar playlists e álbuns"
                maxLength={100}
              />
              {query && (
                <button
                  type="button"
                  className="tracks-search-clear"
                  onClick={() => setSearchDebounced("")}
                  aria-label="Limpar busca"
                >
                  <X size={14} />
                </button>
              )}
            </div>
            <button
              type="button"
              className={`search-tag-chip${sortAz ? " active" : ""}`}
              onClick={() => setSortAz((v) => !v)}
              aria-pressed={sortAz}
            >
              A–Z
            </button>
          </div>
        )}
        <AsyncState loading={loading} error={error} onRetry={reload} />
        {!loading &&
          !error &&
          playlists.length === 0 &&
          (query.trim() ? (
            <EmptyState
              icon={Search}
              title="Nenhuma playlist encontrada"
              text={`Nada em “${query.trim()}”.`}
            />
          ) : (
            <EmptyState
              icon={ListMusic}
              title="Nenhuma playlist na sua biblioteca"
              text="Crie uma playlist pelo menu de uma faixa ou salve uma no YouTube Music."
            />
          ))}
        <div className="playlists-grid">
          {playlists.map((pl) => (
            <PlaylistCard
              key={pl.id}
              playlist={pl}
              onOpen={onSelectPlaylist}
              savable={false}
              showPrivate={showPrivate}
            />
          ))}
        </div>
      </section>

      {/* Playlists salvas (favoritas) — referências locais a playlists de outras pessoas */}
      <section className="content-section" id="saved-playlists-section">
        <div className="section-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Users size={18} />
            <h2 className="section-title">Playlists Salvas</h2>
          </div>
          {savedCommunityPlaylists.length > 0 && (
            <span className="section-subtitle">{savedCommunityPlaylists.length}</span>
          )}
        </div>
        {savedCommunityPlaylists.length === 0 && (
          <EmptyState
            icon={Bookmark}
            title="Nenhuma playlist salva"
            text="Abra uma playlist de outra pessoa e use o ícone de marcar para salvá-la aqui."
          />
        )}
        <div className="playlists-grid">
            {savedCommunityPlaylists.map((pl) => (
              <PlaylistCard
                key={`community-${pl.id}`}
                playlist={pl}
                onOpen={onSelectPlaylist}
                community
                onRemove={removeSavedPlaylist}
              />
            ))}
          </div>
        </section>
    </div>
  );
};
