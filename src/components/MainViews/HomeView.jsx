import React from "react";
import { Play, Sparkles, Shuffle } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, TrackCard, PlaylistCard, CoverImage } from "./shared";
import { shuffleList } from "../../utils/shuffle";

// Cada humor vira uma busca no YouTube Music
const MOOD_QUERIES = {
  workout: "músicas para treinar academia",
  focus: "músicas para foco e estudo",
  chill: "músicas para relaxar",
  commute: "músicas para viajar na estrada",
  party: "músicas para festa animadas"
};

export const HomeView = ({ selectedMood, onSelectPlaylist }) => {
  const { playTrack } = useAudioPlayer();
  const moodQuery = MOOD_QUERIES[selectedMood];

  const feed = useYtm(moodQuery ? null : "home", () => ytm.home());
  const mood = useYtm(moodQuery ? `search:${moodQuery}` : null, () => ytm.search(moodQuery));

  const sections = moodQuery
    ? [
        {
          title: "Para o seu momento",
          tracks: mood.data?.tracks || [],
          playlists: mood.data?.playlists || []
        }
      ]
    : feed.data?.sections || [];
  const state = moodQuery ? mood : feed;

  const allTracks = sections.flatMap((s) => s.tracks);
  const heroTracks = allTracks.slice(0, 3);

  return (
    <div className="home-view animate-fade-in">
      {/* Banner Hero */}
      <section className="hero-banner glass-panel">
        <div className="hero-content">
          <div className="hero-pill">
            <Sparkles size={14} className="text-red-500 mr-1.5" />
            <span>YOUTUBE MUSIC</span>
          </div>
          <h1 className="hero-title">Seu Início</h1>
          <p className="hero-desc">
            Recomendações reais da sua conta do YouTube Music, direto no desktop.
          </p>
          <div className="hero-actions">
            <button
              className="hero-play-btn"
              disabled={allTracks.length === 0}
              onClick={() => playTrack(allTracks[0], allTracks)}
            >
              <Play size={18} fill="currentColor" />
              <span>Tocar Tudo</span>
            </button>
            <button
              className="hero-shuffle-btn"
              disabled={allTracks.length === 0}
              onClick={() => {
                const shuffled = shuffleList(allTracks);
                playTrack(shuffled[0], shuffled);
              }}
            >
              <Shuffle size={18} />
              <span>Aleatório</span>
            </button>
          </div>
        </div>

        <div className="hero-artwork-preview">
          {heroTracks.map((t, i) => (
            <div key={t.id} className={`hero-art-card art-${i + 1}`}>
              <CoverImage src={t.cover} alt={t.title} className="hero-art-img" />
            </div>
          ))}
        </div>
      </section>

      <AsyncState loading={state.loading} error={state.error} onRetry={state.reload} />

      {!state.loading && !state.error && sections.length === 0 && (
        <div className="empty-state-box">
          <h3>Nada para mostrar por aqui ainda.</h3>
        </div>
      )}

      {sections.map((section) => (
        <section key={section.title} className="content-section">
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
                <PlaylistCard key={pl.browseId} playlist={pl} onOpen={onSelectPlaylist} />
              ))}
            </div>
          )}
        </section>
      ))}
    </div>
  );
};
