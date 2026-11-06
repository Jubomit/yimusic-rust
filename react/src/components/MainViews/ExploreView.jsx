import React, { useRef, useState } from "react";
import { TrendingUp, Sparkles, Flame, Disc } from "lucide-react";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, TrackListSection, PlaylistCard } from "./shared";
import { pressable } from "../../utils/a11y";

const GENRES = [
  { name: "Hip-Hop & Trap", query: "hip hop trap", gradient: "linear-gradient(135deg, #f12711 0%, #f5af19 100%)" },
  { name: "Pop Internacional", query: "pop internacional hits", gradient: "linear-gradient(135deg, #b224ef 0%, #7579ff 100%)" },
  { name: "Eletrônica & Synthwave", query: "eletrônica synthwave", gradient: "linear-gradient(135deg, #0061d5 0%, #0a8fb8 100%)" },
  { name: "Rock & Alternativo", query: "rock alternativo", gradient: "linear-gradient(135deg, #ed213a 0%, #93291e 100%)" },
  { name: "R&B & Neo-Soul", query: "r&b neo soul", gradient: "linear-gradient(135deg, #c2255c 0%, #c2410c 100%)" },
  { name: "Lo-Fi & Foco", query: "lofi para focar", gradient: "linear-gradient(135deg, #667eea 0%, #764ba2 100%)" },
  { name: "Sertanejo & Brasil", query: "sertanejo hits", gradient: "linear-gradient(135deg, #11998e 0%, #38ef7d 100%)" },
  { name: "Phonk & Cyberpunk", query: "phonk", gradient: "linear-gradient(135deg, #ff0844 0%, #ffb199 100%)" }
];

const QUICK = [
  { title: "Top Paradas", desc: "Músicas mais tocadas do momento", query: "top músicas mais tocadas brasil", Icon: TrendingUp, color: "text-red-500" },
  { title: "Lançamentos", desc: "Novos singles em destaque", query: "lançamentos músicas novas", Icon: Sparkles, color: "text-yellow-400" },
  { title: "Em Alta", desc: "Os hits mais populares agora", query: "hits virais do momento", Icon: Flame, color: "text-orange-500" }
];

export const ExploreView = ({ onSelectPlaylist }) => {
  const [selected, setSelected] = useState({ title: "Top Paradas", query: QUICK[0].query });
  const resultsRef = useRef(null);
  // Escolher um gênero/parada troca a lista lá embaixo: leva a vista até ela
  const choose = (next) => {
    setSelected(next);
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    requestAnimationFrame(() => resultsRef.current?.scrollIntoView({ behavior: reduce ? "auto" : "smooth", block: "start" }));
  };
  const { data, loading, error, reload } = useYtm(`search:${selected.query}`, () => ytm.search(selected.query));
  const tracks = data?.tracks || [];
  const playlists = data?.playlists || [];

  return (
    <div className="explore-view animate-fade-in">
      <div className="explore-header-row">
        <div>
          <span className="section-subtitle">DESCOBRIR O QUE HÁ DE NOVO</span>
          <h1 className="section-title">Explorar & Paradas</h1>
        </div>
      </div>

      <div className="explore-quick-buttons">
        {QUICK.map(({ title, desc, query, Icon, color }) => (
          <div
            key={title}
            className={`explore-btn-card${selected.query === query ? " is-selected" : ""}`}
            {...pressable(() => choose({ title, query }))}
            aria-pressed={selected.query === query}
          >
            <Icon size={24} className={color} />
            <div>
              <h4>{title}</h4>
              <p>{desc}</p>
            </div>
          </div>
        ))}
      </div>

      <section className="content-section">
        <h2 className="section-title">Humores e Gêneros Musicais</h2>
        <div className="genres-grid">
          {GENRES.map((genre) => (
            <div
              key={genre.name}
              className={`genre-card${selected.query === genre.query ? " is-selected" : ""}`}
              style={{ background: genre.gradient }}
              {...pressable(() => choose({ title: genre.name, query: genre.query }))}
              aria-pressed={selected.query === genre.query}
            >
              <div className="genre-content">
                <h3 className="genre-title">{genre.name}</h3>
              </div>
              <div className="genre-vinyl-deco">
                <Disc size={64} className="opacity-20" />
              </div>
            </div>
          ))}
        </div>
      </section>

      <section className="content-section" ref={resultsRef}>
        <h2 className="section-title">{selected.title}</h2>
        <AsyncState loading={loading} error={error} onRetry={reload} />
        <TrackListSection key={selected.query} tracks={tracks} />
        {playlists.length > 0 && (
          <div className="playlists-grid" style={{ marginTop: 24 }}>
            {playlists.map((pl) => (
              <PlaylistCard key={pl.id} playlist={pl} onOpen={onSelectPlaylist} />
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
