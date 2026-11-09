import React, { useEffect, useState } from "react";
import { Search, Play, Music, X } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useOpenArtist } from "../../context/ArtistNavContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { useSearchHistory } from "../../hooks/useSearchHistory";
import { ArtistLink, AsyncState, EmptyState, TrackListSection, PlaylistCard, CoverImage } from "./shared";

const SUGGESTIONS = ["Top Brasil", "Lo-Fi", "Rock clássico", "Sertanejo", "Pop", "Hip-Hop"];

const TABS = [
  { key: "all", label: "Tudo" },
  { key: "tracks", label: "Músicas" },
  { key: "videos", label: "Vídeos" },
  { key: "albums", label: "Álbuns" },
  { key: "artists", label: "Artistas" },
  { key: "playlists", label: "Playlists" }
];

export const SearchView = ({ searchQuery, setSearchQuery, onSelectPlaylist }) => {
  const { playTrack, isPlaylistPrivate } = useAudioPlayer();
  const openArtist = useOpenArtist();
  const { history, remember, clear: clearHistory } = useSearchHistory();

  // Espera o usuário parar de digitar antes de consultar
  const [debounced, setDebounced] = useState(searchQuery.trim());
  useEffect(() => {
    const t = setTimeout(() => setDebounced(searchQuery.trim()), 400);
    return () => clearTimeout(t);
  }, [searchQuery]);

  // Chave sem caixa nem espaços repetidos: "Pop" e "pop" usam o mesmo resultado em cache
  const searchKey = debounced ? `search:${debounced.toLowerCase().replace(/\s+/g, " ")}` : null;
  const { data, loading, error, reload } = useYtm(searchKey, () => ytm.search(debounced));
  const tracks = data?.tracks || [];
  const videos = data?.videos || [];
  const artists = data?.artists || [];
  // Playlists ocultas no app não aparecem (o PlaylistCard já as esconde; aqui elas também não contam nas abas)
  const visibleCards = (data?.playlists || []).filter((pl) => pl.kind === "album" || !isPlaylistPrivate(pl.id));
  const albums = visibleCards.filter((pl) => pl.kind === "album");
  const playlists = visibleCards.filter((pl) => pl.kind !== "album");
  const hasResults = tracks.length + videos.length + artists.length + albums.length + playlists.length > 0;

  // Só termos que renderam resultado entram nos recentes
  useEffect(() => {
    if (debounced && hasResults) remember(debounced);
  }, [debounced, hasResults, remember]);

  // A aba vale para o termo atual; outro termo volta para "Tudo"
  const [tabState, setTabState] = useState({ term: "", tab: "all" });
  const tab = tabState.term === debounced ? tabState.tab : "all";
  const counts = { all: 1, tracks: tracks.length, videos: videos.length, albums: albums.length, artists: artists.length, playlists: playlists.length };
  const showTracks = tab === "all" || tab === "tracks";
  const showVideos = tab === "all" || tab === "videos";
  const showAlbums = tab === "all" || tab === "albums";
  const showArtists = tab === "all" || tab === "artists";
  const showPlaylists = tab === "all" || tab === "playlists";

  return (
    <div className="search-view animate-fade-in">
      <div className="section-header">
        <div>
          <span className="section-subtitle">RESULTADOS DE PESQUISA</span>
          <h1 className="section-title">
            {!debounced ? "Explorar Pesquisa" : data?.fromLink ? "Faixa do link" : `Resultados para "${debounced}"`}
          </h1>
          {/* O YouTube corrigiu a busca (erro de digitação): os resultados são do termo corrigido */}
          {data?.correctedQuery && (
            <p className="search-corrected">
              Mostrando resultados para <strong>{data.correctedQuery}</strong>
            </p>
          )}
        </div>
      </div>

      {history.length > 0 && (
        <div className="search-suggestions-row">
          <span className="search-row-label">RECENTES:</span>
          {history.map((term) => (
            <button key={term} className="search-tag-chip" onClick={() => setSearchQuery(term)}>
              {term}
            </button>
          ))}
          <button className="search-tag-chip" onClick={clearHistory} aria-label="Limpar buscas recentes" title="Limpar buscas recentes">
            <X size={12} />
          </button>
        </div>
      )}

      <div className="search-suggestions-row">
        <span className="search-row-label">POPULARES:</span>
        {SUGGESTIONS.map((sug) => (
          <button key={sug} className="search-tag-chip" onClick={() => setSearchQuery(sug)}>
            {sug}
          </button>
        ))}
      </div>

      {debounced ? (
        <>
          <AsyncState loading={loading} error={error} onRetry={reload} label="Buscando no YouTube Music..." variant="list" />

          {!loading && !error && !hasResults && (
            <EmptyState
              icon={Search}
              title={data?.fromLink ? "Não foi possível abrir este link" : `Nenhum resultado encontrado para "${debounced}"`}
              text={
                data?.fromLink
                  ? "O vídeo pode ter sido removido, ser privado ou o link estar incompleto."
                  : "Tente procurar por outro artista, título ou gênero musical."
              }
            />
          )}

          {hasResults && (
            <div className="search-tabs" role="group" aria-label="Tipo de resultado">
              {TABS.filter((t) => counts[t.key] > 0).map((t) => (
                <button
                  key={t.key}
                  type="button"
                  aria-pressed={tab === t.key}
                  className={`search-tag-chip${tab === t.key ? " active" : ""}`}
                  onClick={() => setTabState({ term: debounced, tab: t.key })}
                >
                  {t.label}
                </button>
              ))}
            </div>
          )}

          {showTracks && tracks.length > 0 && (
            <>
              {tab === "all" && (
                <section className="content-section">
                  <h3 className="section-title">Melhor Resultado</h3>
                  {/* Clique no cartão toca (mouse); pelo teclado, o botão Play. Sem role=button: há links dentro */}
                  <div className="top-result-card glass-panel" onClick={() => playTrack(tracks[0], tracks)}>
                    <CoverImage src={tracks[0].cover} alt={tracks[0].title} className="top-result-img" />
                    <div className="top-result-info">
                      <span className="top-result-type">{tracks[0].kind === "video" ? "VÍDEO" : "MÚSICA"}</span>
                      <h2 className="top-result-title">{tracks[0].title}</h2>
                      <p className="top-result-artist">
                        <ArtistLink track={tracks[0]} />
                        {tracks[0].album ? ` • ${tracks[0].album}` : ""}
                      </p>
                    </div>
                    <button
                      className="top-result-play-btn"
                      title="Tocar"
                      aria-label="Tocar"
                      onClick={(e) => {
                        e.stopPropagation();
                        playTrack(tracks[0], tracks);
                      }}
                    >
                      <Play size={22} fill="currentColor" />
                    </button>
                  </div>
                </section>
              )}

              <section className="content-section">
                <h3 className="section-title">Músicas ({tracks.length})</h3>
                <TrackListSection key={debounced} tracks={tracks} />
              </section>
            </>
          )}

          {showVideos && videos.length > 0 && (
            <section className="content-section">
              <h3 className="section-title">Vídeos ({videos.length})</h3>
              <TrackListSection key={`videos-${debounced}`} tracks={videos} />
            </section>
          )}

          {showAlbums && albums.length > 0 && (
            <section className="content-section">
              <h3 className="section-title">Álbuns</h3>
              <div className="playlists-grid">
                {albums.map((pl) => (
                  <PlaylistCard key={pl.id} playlist={pl} onOpen={onSelectPlaylist} />
                ))}
              </div>
            </section>
          )}

          {showArtists && artists.length > 0 && (
            <section className="content-section">
              <h3 className="section-title">Artistas</h3>
              <div className="artists-grid">
                {artists.map((a) => (
                  <button
                    key={a.id || a.name}
                    type="button"
                    className="artist-result-card"
                    onClick={() => openArtist(a)}
                    disabled={!a.id}
                    title={a.id ? `Abrir ${a.name}` : `${a.name} (sem perfil linkado)`}
                  >
                    <CoverImage src={a.cover} alt={a.name} className="artist-result-thumb" />
                    <span className="artist-result-name">{a.name}</span>
                  </button>
                ))}
              </div>
            </section>
          )}

          {showPlaylists && playlists.length > 0 && (
            <section className="content-section">
              <h3 className="section-title">Playlists</h3>
              <div className="playlists-grid">
                {playlists.map((pl) => (
                  <PlaylistCard key={pl.id} playlist={pl} onOpen={onSelectPlaylist} />
                ))}
              </div>
            </section>
          )}
        </>
      ) : (
        <div className="search-landing-prompt">
          <div className="landing-card glass-panel">
            <Music size={42} />
            <h3>Busca no YouTube Music</h3>
            <p>Digite o nome de uma música, artista, álbum ou gênero para ouvir instantaneamente.</p>
          </div>
        </div>
      )}
    </div>
  );
};
