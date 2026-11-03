import React, { useState } from "react";
import { Heart, Play, DownloadCloud, Clock, Eye, EyeOff, ListMusic, Search, X } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, EmptyState, TrackCard, PlaylistCard } from "./shared";
import { pressable } from "../../utils/a11y";
import { isSystemPlaylist } from "../../utils/playlists";
import { normalize } from "../../utils/trackFilter";

export const LibraryView = ({ onSelectPlaylist, setActiveTab }) => {
  const { likedTrackIds, likedSet, history, playTrack, likedTracksData, isPlaylistPrivate } = useAudioPlayer();
  const [showPrivate, setShowPrivate] = useState(false);
  const [query, setQuery] = useState("");
  const [sortAz, setSortAz] = useState(false);
  const [showAllRecent, setShowAllRecent] = useState(false);
  const { data, loading, error, reload } = useYtm("library", () => ytm.library());
  // Curtidas (LM) e Episódios (SE) têm card/entrada própria: não repetir na grade
  const allPlaylists = (data?.playlists || []).filter((pl) => !isSystemPlaylist(pl));
  const privateCount = allPlaylists.filter((pl) => isPlaylistPrivate(pl.id)).length;
  const visible = showPrivate ? allPlaylists : allPlaylists.filter((pl) => !isPlaylistPrivate(pl.id));
  const q = normalize(query.trim());
  const filtered = q ? visible.filter((pl) => normalize(pl.title || "").includes(q)) : visible;
  const playlists = sortAz ? [...filtered].sort((a, b) => (a.title || "").localeCompare(b.title || "", "pt-BR")) : filtered;
  const likedTracks = Object.values(likedTracksData).filter((t) => likedSet.has(t.id));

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
            <p>{likedTrackIds.length} faixas salvas</p>
          </div>
          <button
            className="lib-play-hover"
            onClick={async (e) => {
              e.stopPropagation();
              // Toca todas as curtidas da conta (não só as da sessão); sem rede/lista, cai nas locais ou abre a tela
              try {
                const liked = await ytm.liked();
                const tracks = (liked?.tracks || []).filter((t) => likedSet.has(t.id) || !likedTrackIds.length);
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

        {/* Recurso ainda não existe: sem ação (a tela Downloads continua só na barra lateral, marcada "Em breve") */}
        <div className="lib-card lib-card-soon" role="group" aria-disabled="true" aria-label="Downloads Offline, em breve">
          <div className="lib-card-icon">
            <DownloadCloud size={32} />
          </div>
          <div className="lib-card-info">
            <h2>Downloads Offline</h2>
            <p>Em breve</p>
          </div>
        </div>
      </div>

      {history.length > 0 && (
        <section className="content-section">
          <div className="section-header">
            <div className="flex items-center gap-2">
              <Clock size={18} />
              <h2 className="section-title text-xl">Tocadas Recentemente</h2>
            </div>
            {history.length > 4 && (
              <button type="button" className="search-tag-chip" onClick={() => setShowAllRecent((v) => !v)} aria-expanded={showAllRecent}>
                {showAllRecent ? "Ver menos" : `Ver tudo (${history.length})`}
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
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && query && (e.stopPropagation(), setQuery(""))}
                placeholder="Buscar playlists e álbuns"
                aria-label="Buscar playlists e álbuns"
                maxLength={100}
              />
              {query && (
                <button type="button" className="tracks-search-clear" onClick={() => setQuery("")} aria-label="Limpar busca">
                  <X size={14} />
                </button>
              )}
            </div>
            <button type="button" className={`search-tag-chip${sortAz ? " active" : ""}`} onClick={() => setSortAz((v) => !v)} aria-pressed={sortAz}>
              A–Z
            </button>
          </div>
        )}
        <AsyncState loading={loading} error={error} onRetry={reload} />
        {!loading && !error && playlists.length === 0 && (
          query.trim() ? (
            <EmptyState icon={Search} title="Nenhuma playlist encontrada" text={`Nada em “${query.trim()}”.`} />
          ) : (
            <EmptyState icon={ListMusic} title="Nenhuma playlist na sua biblioteca" text="Crie uma playlist pelo menu de uma faixa ou salve uma no YouTube Music." />
          )
        )}
        <div className="playlists-grid">
          {playlists.map((pl) => (
            <PlaylistCard key={pl.id} playlist={pl} onOpen={onSelectPlaylist} showPrivate={showPrivate} />
          ))}
        </div>
      </section>
    </div>
  );
};
