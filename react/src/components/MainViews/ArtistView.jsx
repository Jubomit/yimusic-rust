import React, { useMemo, useRef, useState } from "react";
import { ArrowLeft, Play, Shuffle, Clock, SearchX, UserRound } from "lucide-react";
import { useTrackActions } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { useHeroAccent } from "../../hooks/useHeroAccent";
import { AsyncState, CoverImage, EmptyState, PlaylistCard, TrackCard, TrackToolbar, VirtualTrackList } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { filterTracks, sortTracks } from "../../utils/trackFilter";

// Perfil do artista: todas as músicas (até onde o YouTube Music lista) + álbuns, singles, vídeos...
// artist = { id, name } vindo do clique; o resto chega do main (ytm.artist)
export const ArtistView = ({ artist, onBack, onSelectPlaylist }) => {
  // Ações estáveis: a página não re-renderiza a cada mudança do player (volume, posição...)
  const { playTrack } = useTrackActions();
  const { data, loading, error, reload } = useYtm(artist ? `artist:${artist.id}` : null, () => ytm.artist(artist.id));

  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("default");
  // #47: bio expansível (o clamp de 3 linhas zera com .bio-open)
  const [bioOpen, setBioOpen] = useState(false);
  const tracks = useMemo(() => data?.tracks || [], [data]);
  // O que o usuário vê é o que toca: Reproduzir, Aleatório e fila usam esta lista
  const visibleTracks = useMemo(() => sortTracks(filterTracks(tracks, query), sort), [tracks, query, sort]);
  // #43: cor da capa para o gradiente/blurred do hero (mesmo padrão do PlaylistDetailView)
  const heroAccent = useHeroAccent(data?.cover);
  // #45: rolagem até a lista completa a partir do "Ver tudo" das Top músicas
  const songsRef = useRef(null);
  const bioLong = (data?.description || "").length > 200;

  if (!artist) return null;

  const name = data?.name || artist.name;
  const sections = data?.sections || [];
  const empty = !loading && !error && tracks.length === 0 && sections.length === 0;

  return (
    <div className="artist-view animate-fade-in">
      <button type="button" className="artist-back-btn" onClick={onBack}>
        <ArrowLeft size={16} aria-hidden="true" />
        <span>Voltar</span>
      </button>

      <div className="playlist-detail-hero artist-hero" style={heroAccent ? { "--hero-accent": heroAccent } : undefined}>
        <div className="detail-cover-box artist-cover-box">
          {data?.cover ? <CoverImage src={data.cover} alt={name} /> : <UserRound size={72} aria-hidden="true" />}
        </div>
        <div className="detail-meta">
          <span className="detail-type">ARTISTA</span>
          <h1 className="detail-title">{name}</h1>
          {data?.description && (
            <>
              <p className={`detail-desc artist-desc${bioOpen ? " bio-open" : ""}`}>{data.description}</p>
              {bioLong && (
                <button type="button" className="bio-toggle" onClick={() => setBioOpen((v) => !v)}>
                  {bioOpen ? "Menos" : "Mais"}
                </button>
              )}
            </>
          )}
          <div className="detail-stats">
            <span>YouTube Music{tracks.length ? ` • ${tracks.length} músicas` : ""}</span>
          </div>
          {visibleTracks.length > 0 && (
            <div className="detail-actions-row">
              <button className="hero-play-btn" onClick={() => playTrack(visibleTracks[0], visibleTracks)}>
                <Play size={18} fill="currentColor" />
                <span>Reproduzir</span>
              </button>
              <button
                className="hero-shuffle-btn"
                onClick={() => {
                  const shuffled = shuffleList(visibleTracks);
                  playTrack(shuffled[0], shuffled);
                }}
              >
                <Shuffle size={18} />
                <span>Aleatório</span>
              </button>
            </div>
          )}
        </div>
      </div>

      <AsyncState loading={loading} error={error} onRetry={reload} variant="list" />
      {empty && <EmptyState icon={UserRound} title="Nada encontrado para este artista" text="O YouTube Music não devolveu músicas para esse perfil." />}

      {tracks.length > 0 && (
        <>
          {/* #45: as 5 primeiras da lista completa como "Top músicas"; "Ver tudo" rola até a lista */}
          <section className="content-section">
            <div className="section-header">
              <h2 className="section-title">Top músicas</h2>
              <button
                type="button"
                className="section-more-btn"
                onClick={() => songsRef.current?.scrollIntoView({ behavior: "smooth", block: "start" })}
              >
                Ver tudo
              </button>
            </div>
            <div className="quick-picks-grid">
              {tracks.slice(0, 5).map((track) => (
                <TrackCard key={track.id} track={track} queue={tracks} />
              ))}
            </div>
          </section>

          <section className="content-section artist-songs" ref={songsRef}>
            <div className="section-header">
              <h2 className="section-title">Músicas</h2>
            </div>
          <TrackToolbar query={query} onQuery={setQuery} sort={sort} onSort={setSort} shown={visibleTracks.length} total={tracks.length} />
          {visibleTracks.length === 0 ? (
            <div className="empty-state-box">
              <SearchX size={48} className="empty-icon" />
              <h3>Nenhuma música encontrada</h3>
              <p>Nada em “{query.trim()}”. Tente outro título ou álbum.</p>
            </div>
          ) : (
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
              <VirtualTrackList tracks={visibleTracks} queue={visibleTracks} />
            </div>
          )}
          </section>
            </>
      )}

      {sections.map((section, i) => (
        <section key={`${i}-${section.title}`} className="content-section">
          <div className="section-header">
            <h2 className="section-title">{section.title}</h2>
          </div>
          {section.tracks.length > 0 && (
            <div className="quick-picks-grid">
              {section.tracks.map((track) => (
                <TrackCard key={track.id} track={track} queue={section.tracks} />
              ))}
            </div>
          )}
          {section.playlists.length > 0 && (
            <div className="playlists-grid">
              {section.playlists.map((pl) => (
                <PlaylistCard key={pl.id} playlist={pl} onOpen={onSelectPlaylist} />
              ))}
            </div>
          )}
        </section>
      ))}
    </div>
  );
};
