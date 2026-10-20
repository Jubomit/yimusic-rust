import React, { useState } from "react";
import { Heart, Play, DownloadCloud, Clock, Eye, EyeOff } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, TrackCard, PlaylistCard } from "./shared";
import { pressable } from "../../utils/a11y";
import { isSystemPlaylist } from "../../utils/playlists";

export const LibraryView = ({ onSelectPlaylist, setActiveTab }) => {
  const { likedTrackIds, likedSet, history, playTrack, likedTracksData, isPlaylistPrivate } = useAudioPlayer();
  const [showPrivate, setShowPrivate] = useState(false);
  const { data, loading, error, reload } = useYtm("library", () => ytm.library());
  // Curtidas (LM) e Episódios (SE) têm card/entrada própria: não repetir na grade
  const allPlaylists = (data?.playlists || []).filter((pl) => !isSystemPlaylist(pl));
  const privateCount = allPlaylists.filter((pl) => isPlaylistPrivate(pl.id)).length;
  const playlists = showPrivate ? allPlaylists : allPlaylists.filter((pl) => !isPlaylistPrivate(pl.id));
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

        <div className="lib-card download-gradient" {...pressable(() => setActiveTab("downloads"))}>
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
              <Clock size={18} className="text-gray-400" />
              <h2 className="section-title text-xl">Tocadas Recentemente</h2>
            </div>
          </div>
          <div className="quick-picks-grid">
            {history.slice(0, 4).map((track) => (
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
        <AsyncState loading={loading} error={error} onRetry={reload} />
        {!loading && !error && playlists.length === 0 && (
          <div className="empty-state-box">
            <h3>Nenhuma playlist na sua biblioteca.</h3>
          </div>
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
