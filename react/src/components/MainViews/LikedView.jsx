import React, { useEffect, useMemo, useState } from "react";
import { Heart, Play, Shuffle, Clock, Music, SearchX, DownloadCloud, Check, Loader2 } from "lucide-react"; // [FEATURE:DOWNLOADS]
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ytm } from "../../services/ytm";
import { useYtm } from "../../hooks/useYtm";
import { AsyncState, EmptyState, TrackToolbar, VirtualTrackList } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { filterTracks, sortTracks } from "../../utils/trackFilter";
// [FEATURE:DOWNLOADS] INÍCIO — Suporte a download em lote das Músicas Curtidas
import { isDownloadsAvailable } from "../../services/downloads";
// [FEATURE:DOWNLOADS] FIM

export const LikedView = () => {
  const { likedSet, likedTracksData, setLikedTrackIds, playTrack, downloadTracks, downloadedSet, queuedSet } = useAudioPlayer(); // [FEATURE:DOWNLOADS]
  const { data, loading, error, reload } = useYtm("liked", () => ytm.liked());

  // Curtidas da conta passam a valer também localmente (coração aceso nas outras telas)
  useEffect(() => {
    if (!data?.tracks?.length) return;
    setLikedTrackIds((prev) => {
      const merged = new Set([...prev, ...data.tracks.map((t) => t.id)]);
      return merged.size === prev.length ? prev : [...merged];
    });
  }, [data, setLikedTrackIds]);

  // Faixas da conta + curtidas nesta sessão, respeitando descurtidas
  const likedTracks = useMemo(() => {
    const byId = new Map();
    for (const t of data?.tracks || []) byId.set(t.id, t);
    for (const t of Object.values(likedTracksData)) if (!byId.has(t.id)) byId.set(t.id, t);
    return [...byId.values()].filter((t) => likedSet.has(t.id));
  }, [data, likedTracksData, likedSet]);

  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("default");
  // [FEATURE:DOWNLOADS] INÍCIO — Estado de download offline das curtidas visíveis
  const allLikedDownloaded = likedTracks.length > 0 && likedTracks.every((t) => downloadedSet?.has(t.id));
  const someLikedQueued = likedTracks.some((t) => queuedSet?.has(t.id));
  // [FEATURE:DOWNLOADS] FIM
  const visibleTracks = useMemo(
    () => sortTracks(filterTracks(likedTracks, query), sort),
    [likedTracks, query, sort]
  );

  return (
    <div className="liked-view animate-fade-in">
      <div className="playlist-detail-hero liked-hero">
        <div className="detail-cover-box liked-box">
          <Heart size={80} fill="#ffffff" />
        </div>
        <div className="detail-meta">
          <span className="detail-type">PLAYLIST AUTOMÁTICA</span>
          <h1 className="detail-title">Músicas Curtidas</h1>
          <p className="detail-desc">Suas músicas curtidas no YouTube Music.</p>
          <div className="detail-stats">
            <span>Você • {likedTracks.length} músicas</span>
          </div>

          <div className="detail-actions-row">
            {/* [FEATURE:DOWNLOADS] INÍCIO — Botão para baixar todas as Músicas Curtidas */}
            {isDownloadsAvailable() && visibleTracks.length > 0 && (
              <button
                type="button"
                className={`hero-shuffle-btn ${allLikedDownloaded ? "is-downloaded" : ""}`}
                onClick={() => downloadTracks(visibleTracks, "Músicas Curtidas")}
                style={{ order: 3 }}
                title={allLikedDownloaded ? "Todas as curtidas já estão salvas offline" : "Baixar músicas curtidas para ouvir offline"}
              >
                {allLikedDownloaded ? (
                  <Check size={18} />
                ) : someLikedQueued ? (
                  <Loader2 size={18} className="animate-spin" />
                ) : (
                  <DownloadCloud size={18} />
                )}
                <span>{allLikedDownloaded ? "Baixadas" : someLikedQueued ? "Baixando…" : "Baixar"}</span>
              </button>
            )}
            {/* [FEATURE:DOWNLOADS] FIM */}
            {visibleTracks.length > 0 && (
              <>
                <button
                  className="hero-play-btn"
                  onClick={() => playTrack(visibleTracks[0], visibleTracks)}
                >
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir Tudo</span>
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
              </>
            )}
          </div>
        </div>
      </div>

      <div className="tracks-table-container">
        <AsyncState
          loading={loading && likedTracks.length === 0}
          error={likedTracks.length === 0 ? error : null}
          onRetry={reload}
          variant="list"
        />
        {likedTracks.length > 0 && (
          <TrackToolbar
            query={query}
            onQuery={setQuery}
            sort={sort}
            onSort={setSort}
            shown={visibleTracks.length}
            total={likedTracks.length}
          />
        )}
        {likedTracks.length > 0 && visibleTracks.length === 0 && (
          <EmptyState
            icon={SearchX}
            title="Nenhuma música encontrada"
            text={`Nada em “${query.trim()}”. Tente outro título, artista ou álbum.`}
          />
        )}
        {likedTracks.length > 0 ? (
          visibleTracks.length > 0 && (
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
          )
        ) : (
          !loading &&
          !error && (
            <EmptyState
              icon={Music}
              title="Nenhuma música curtida ainda"
              text="Clique no coração de uma música para salvá-la aqui e na sua conta."
            />
          )
        )}
      </div>
    </div>
  );
};
