import React, { useMemo, useState } from "react";
import { Play, Sparkles, Shuffle } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, EmptyState, TrackCard, PlaylistCard, CoverImage } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { normalize } from "../../utils/trackFilter";

const COVERS_TITLE = "covers e remixes";
// No feed real a seção vem como "Vídeos de música recomendados"
const isRecommendedTitle = (title) => /recomendad/.test(normalize(title));
// Faixas visíveis antes do "Ver mais": "Ouvir de novo" curta, recomendados em destaque
const RECOMMENDED_COLLAPSED = 24;
const LISTEN_AGAIN_COLLAPSED = 6;
const collapsedLimit = (title) =>
  isRecommendedTitle(title) ? RECOMMENDED_COLLAPSED : normalize(title).trim() === "ouvir de novo" ? LISTEN_AGAIN_COLLAPSED : 0;

const dedupeBy = (list, key) => {
  const seen = new Set();
  return list.filter((x) => !seen.has(x[key]) && seen.add(x[key]));
};

const RECOMMENDED_FALLBACK_TITLE = "Músicas recomendadas";

// "Covers e remixes" sai; suas faixas entram em "Músicas recomendadas", que desce para abaixo das playlists
// (ver `placeBelowPlaylists`). O feed muda: sem seção de recomendados, a de covers vira ela (antes era
// apagada e as faixas sumiam)
const mergeCoversIntoRecommended = (sections) => {
  const isTitle = (s, title) => normalize(s.title).trim() === title;
  const covers = sections.find((s) => isTitle(s, COVERS_TITLE));
  if (!covers) return sections;
  const recommended = sections.find((s) => isRecommendedTitle(s.title));
  const merged = recommended
    ? {
        ...recommended,
        tracks: dedupeBy([...recommended.tracks, ...covers.tracks], "id"),
        playlists: dedupeBy([...recommended.playlists, ...covers.playlists], "id")
      }
    : { ...covers, title: RECOMMENDED_FALLBACK_TITLE };
  return placeBelowPlaylists(sections.filter((s) => s !== recommended).map((s) => (s === covers ? merged : s)), merged);
};

// Recomendados descem para logo abaixo das playlists (seções só de playlists) que vêm depois de "Ouvir de novo".
// Sem "Ouvir de novo" no feed, a ordem fica como está
const placeBelowPlaylists = (sections, recommended) => {
  const listenAgain = sections.findIndex((s) => normalize(s.title).trim() === "ouvir de novo");
  if (listenAgain < 0) return sections;
  const rest = sections.filter((s) => s !== recommended);
  const base = rest.findIndex((s) => normalize(s.title).trim() === "ouvir de novo");
  let at = base + 1;
  while (at < rest.length && rest[at].tracks.length === 0 && rest[at].playlists.length > 0) at++;
  return [...rest.slice(0, at), recommended, ...rest.slice(at)];
};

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

  const [expanded, setExpanded] = useState({}); // título da seção → "Ver mais" aberto

  const feedSections = useMemo(
    () => mergeCoversIntoRecommended(feed.data?.sections || []),
    [feed.data]
  );
  const sections = useMemo(
    () =>
      moodQuery
        ? [
            {
              title: "Para o seu momento",
              tracks: mood.data?.tracks || [],
              playlists: mood.data?.playlists || []
            }
          ]
        : feedSections,
    [moodQuery, mood.data, feedSections]
  );
  const state = moodQuery ? mood : feed;

  // A mesma faixa pode estar em duas seções: a fila não pode ter cópias (clicar na 2ª pularia para a 1ª).
  // useMemo: dedupe/flatMap rodavam a cada render (toggle "Ver mais", mudança do pai).
  const allTracks = useMemo(() => dedupeBy(sections.flatMap((s) => s.tracks), "id"), [sections]);
  const heroTracks = allTracks.slice(0, 3);

  return (
    <div className="home-view animate-fade-in">
      {/* Banner Hero */}
      <section className="hero-banner glass-panel">
        <div className="hero-content">
          <div className="hero-pill">
            <Sparkles size={14} />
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
        <EmptyState title="Nada para mostrar por aqui ainda" text="Toque algumas músicas e o YouTube Music monta recomendações para você." />
      )}

      {sections.map((section, sectionIndex) => {
        const limit = moodQuery ? 0 : collapsedLimit(section.title);
        const canCollapse = limit > 0 && section.tracks.length > limit;
        const isOpen = !!expanded[section.title];
        const shownTracks = canCollapse && !isOpen ? section.tracks.slice(0, limit) : section.tracks;
        return (
        <section key={`${sectionIndex}-${section.title}`} className="content-section">
          <div className="section-header">
            <h2 className="section-title">{section.title}</h2>
            {canCollapse && (
              <button
                type="button"
                className="section-more-btn"
                aria-expanded={isOpen}
                onClick={() => setExpanded((e) => ({ ...e, [section.title]: !isOpen }))}
              >
                {isOpen ? "Ver menos" : `Ver mais (${section.tracks.length - limit})`}
              </button>
            )}
          </div>

          {shownTracks.length > 0 && (
            <div className="quick-picks-grid">
              {shownTracks.map((track) => (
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
        );
      })}
    </div>
  );
};
