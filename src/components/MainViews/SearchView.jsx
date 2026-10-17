import React, { useEffect, useState } from "react";
import { Search, Play, Music } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, TrackRow, PlaylistCard, CoverImage } from "./shared";
import { pressable } from "../../utils/a11y";

const SUGGESTIONS = ["Top Brasil", "Lo-Fi", "Rock clássico", "Sertanejo", "Pop", "Hip-Hop"];

export const SearchView = ({ searchQuery, setSearchQuery, onSelectPlaylist }) => {
  const { playTrack } = useAudioPlayer();

  // Espera o usuário parar de digitar antes de consultar
  const [debounced, setDebounced] = useState(searchQuery.trim());
  useEffect(() => {
    const t = setTimeout(() => setDebounced(searchQuery.trim()), 400);
    return () => clearTimeout(t);
  }, [searchQuery]);

  const { data, loading, error, reload } = useYtm(debounced ? `search:${debounced}` : null, () => ytm.search(debounced));
  const tracks = data?.tracks || [];
  const playlists = data?.playlists || [];

  return (
    <div className="search-view animate-fade-in">
      <div className="section-header">
        <div>
          <span className="section-subtitle">RESULTADOS DE PESQUISA</span>
          <h1 className="section-title">{debounced ? `Resultados para "${debounced}"` : "Explorar Pesquisa"}</h1>
        </div>
      </div>

      <div className="search-suggestions-row">
        <span className="text-xs text-gray-400 font-semibold mr-2">POPULARES:</span>
        {SUGGESTIONS.map((sug) => (
          <button key={sug} className="search-tag-chip" onClick={() => setSearchQuery(sug)}>
            {sug}
          </button>
        ))}
      </div>

      {debounced ? (
        <>
          <AsyncState loading={loading} error={error} onRetry={reload} label="Buscando no YouTube Music..." variant="list" />

          {!loading && !error && tracks.length === 0 && playlists.length === 0 && (
            <div className="empty-state-box">
              <Search size={48} className="empty-icon" />
              <h3>Nenhum resultado encontrado para "{debounced}"</h3>
              <p>Tente procurar por outro artista, título ou gênero musical.</p>
            </div>
          )}

          {tracks.length > 0 && (
            <>
              <section className="content-section">
                <h3 className="section-title text-lg">Melhor Resultado</h3>
                <div className="top-result-card glass-panel" {...pressable(() => playTrack(tracks[0], tracks))}>
                  <CoverImage src={tracks[0].cover} alt={tracks[0].title} className="top-result-img" />
                  <div className="top-result-info">
                    <span className="top-result-type">MÚSICA</span>
                    <h2 className="top-result-title">{tracks[0].title}</h2>
                    <p className="top-result-artist">
                      {tracks[0].artist}
                      {tracks[0].album ? ` • ${tracks[0].album}` : ""}
                    </p>
                  </div>
                  <button className="top-result-play-btn" title="Tocar">
                    <Play size={22} fill="currentColor" />
                  </button>
                </div>
              </section>

              <section className="content-section">
                <h3 className="section-title text-lg">Músicas ({tracks.length})</h3>
                <div className="top-tracks-table">
                  {tracks.map((track) => (
                    <TrackRow key={track.id} track={track} queue={tracks} />
                  ))}
                </div>
              </section>
            </>
          )}

          {playlists.length > 0 && (
            <section className="content-section">
              <h3 className="section-title text-lg">Playlists</h3>
              <div className="playlists-grid">
                {playlists.map((pl) => (
                  <PlaylistCard key={pl.browseId} playlist={pl} onOpen={onSelectPlaylist} />
                ))}
              </div>
            </section>
          )}
        </>
      ) : (
        <div className="search-landing-prompt">
          <div className="landing-card glass-panel">
            <Music size={42} className="text-red-500 mb-3" />
            <h3>Busca Universal no YouTube Music</h3>
            <p>Digite o nome de uma música, artista, álbum ou gênero para ouvir instantaneamente.</p>
          </div>
        </div>
      )}
    </div>
  );
};
