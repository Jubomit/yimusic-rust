// [FEATURE:DOWNLOADS] INÍCIO — Vista principal da aba Downloads Offline.
// Caso deseje remover a funcionalidade de Downloads no futuro, você pode restaurar o placeholder original ou remover a aba seguindo docs/DOWNLOADS_OFFLINE.md.
import React, { useMemo, useState } from "react";
import {
  DownloadCloud,
  Play,
  Shuffle,
  Clock,
  Trash2,
  X,
  RefreshCw,
  Loader2,
  SearchX,
  Sparkles,
  Check,
  WifiOff
} from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { formatBytes, isDownloadsAvailable } from "../../services/downloads";
import { useOnlineStatus } from "../../hooks/useOnlineStatus";
import { AsyncState, CoverImage, EmptyState, TrackToolbar, VirtualTrackList } from "./shared";
import { shuffleList } from "../../utils/shuffle";
import { filterTracks, sortTracks } from "../../utils/trackFilter";

function formatQueueStatus(item) {
  // #49: job em backoff de retry automático — a UI mostra "tentando de novo" no status
  if (item.retrying) {
    const secs = Math.max(0, Math.ceil(item.retryInSeconds || 0));
    const when = secs >= 60 ? `${Math.round(secs / 60)} min` : `${secs} s`;
    return `Tentando de novo em ${when} (tentativa ${item.retryAttempt || 0}/${item.retryTotal || 2})`;
  }
  if (item.status === "error") return item.error || "Falha no download";
  if (item.status === "preparing") return "Preparando stream seguro…";
  if (item.status === "downloading") {
    const pct = Math.min(100, Math.max(0, Math.round(item.progress || 0)));
    if (item.expectedBytes > 0) {
      return `Baixando ${pct}% (${formatBytes(item.receivedBytes)} / ${formatBytes(item.expectedBytes)})`;
    }
    return item.receivedBytes > 0 ? `Baixando (${formatBytes(item.receivedBytes)})` : `Baixando ${pct}%`;
  }
  return "Na fila";
}

export const DownloadsView = ({ onBack, onExplore }) => {
  const {
    downloadedTracks,
    downloadQueue,
    downloadsTotalBytes,
    downloadsLoading,
    autoDownload,
    setAutoDownload,
    downloadTrack,
    cancelDownload,
    clearAllDownloads,
    playTrack
  } = useAudioPlayer();

  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("default");
  // Confirmação de "Limpar tudo": idle | confirm | busy
  const [clearState, setClearState] = useState("idle");

  const visibleTracks = useMemo(
    () => sortTracks(filterTracks(downloadedTracks, query), sort),
    [downloadedTracks, query, sort]
  );

  const handleConfirmClear = async () => {
    if (clearState === "busy") return;
    setClearState("busy");
    try {
      await clearAllDownloads();
    } finally {
      setClearState("idle");
    }
  };

  const activeJobsCount = downloadQueue.filter((q) => q.status !== "error").length;
  const isOnline = useOnlineStatus();

  return (
    <div className="downloads-view animate-fade-in">
      {/* #52: banner discreto de modo offline (sem rede, toca as faixas baixadas) */}
      {!isOnline && (
        <div className="downloads-offline-banner" role="status">
          <WifiOff size={15} aria-hidden="true" />
          <span>Sem conexão — tocando suas faixas baixadas</span>
        </div>
      )}
      <div className="playlist-detail-hero">
        <div className="detail-cover-box downloads-box">
          <DownloadCloud size={80} strokeWidth={1.8} />
        </div>
        <div className="detail-meta">
          <span className="detail-type">ARMAZENAMENTO OFFLINE DESKTOP</span>
          <h1 className="detail-title">Downloads Offline</h1>
          <p className="detail-desc">
            Músicas salvas no seu computador para ouvir sem internet, com equalizador, normalização e letras em cache.
          </p>
          <div className="detail-stats">
            <span>
              {downloadedTracks.length} {downloadedTracks.length === 1 ? "música salva" : "músicas salvas"} •{" "}
              {formatBytes(downloadsTotalBytes)} ocupados
            </span>
          </div>

          <div className="detail-actions-row">
            {visibleTracks.length > 0 && (
              <>
                <button
                  type="button"
                  className="hero-play-btn"
                  onClick={() => playTrack(visibleTracks[0], visibleTracks)}
                >
                  <Play size={18} fill="currentColor" />
                  <span>Reproduzir Tudo</span>
                </button>
                <button
                  type="button"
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

            {isDownloadsAvailable() && (
              <button
                type="button"
                className={`downloads-auto-toggle ${autoDownload ? "active" : ""}`}
                onClick={() => setAutoDownload(!autoDownload)}
                aria-pressed={autoDownload}
                title="Salva automaticamente no computador as músicas que você ouvir por mais de 20 segundos"
              >
                {autoDownload ? <Check size={16} /> : <Sparkles size={16} />}
                <span>Baixar ao ouvir</span>
              </button>
            )}

            {downloadedTracks.length > 0 && (
              <button
                type="button"
                className="hero-shuffle-btn"
                onClick={() => setClearState((s) => (s === "confirm" ? "idle" : "confirm"))}
              >
                <Trash2 size={16} />
                <span>Limpar tudo</span>
              </button>
            )}
          </div>

          {clearState !== "idle" && (
            <div className="detail-dedupe-confirm" role="alert">
              <span>
                Remover todas as {downloadedTracks.length} músicas baixadas ({formatBytes(downloadsTotalBytes)}) deste computador?
              </span>
              <button
                type="button"
                className="am-btn"
                onClick={() => setClearState("idle")}
                disabled={clearState === "busy"}
              >
                Cancelar
              </button>
              <button
                type="button"
                className="am-btn am-btn-danger-solid"
                onClick={handleConfirmClear}
                disabled={clearState === "busy"}
              >
                {clearState === "busy" ? <Loader2 size={14} className="animate-spin" /> : null}
                <span>Apagar downloads</span>
              </button>
            </div>
          )}
        </div>
      </div>

      {downloadQueue.length > 0 && (
        <section className="downloads-queue-panel" aria-label="Fila de downloads">
          <div className="downloads-queue-header">
            <div className="downloads-queue-title">
              {activeJobsCount > 0 ? (
                <Loader2 size={15} className="animate-spin" />
              ) : (
                <DownloadCloud size={15} />
              )}
              <span>
                Fila de Downloads ({downloadQueue.length})
              </span>
            </div>
            <button
              type="button"
              className="storage-btn"
              onClick={() => cancelDownload("all")}
            >
              <X size={14} />
              <span>{activeJobsCount > 0 ? "Cancelar fila" : "Limpar fila"}</span>
            </button>
          </div>

          <div className="downloads-queue-list custom-scrollbar">
            {downloadQueue.map((item) => {
              const isError = item.status === "error";
              const isPreparing = item.status === "preparing";
              const pct = Math.min(100, Math.max(0, Math.round(item.progress || 0)));
              return (
                <div
                  key={item.id}
                  className={`downloads-queue-item ${isError ? "has-error" : ""}`}
                >
                  <CoverImage
                    src={item.cover}
                    alt={item.title}
                    className="downloads-queue-thumb"
                  />
                  <div className="downloads-queue-meta">
                    <div className="downloads-queue-row-top">
                      <span className="downloads-queue-track">
                        {item.title}{" "}
                        {item.artist && (
                          <span className="downloads-queue-artist">• {item.artist}</span>
                        )}
                      </span>
                      <span className={`downloads-queue-status ${isError ? "error" : ""}`}>
                        {formatQueueStatus(item)}
                      </span>
                    </div>
                    {!isError && (
                      <div className="downloads-progress-track" aria-hidden="true">
                        <div
                          className={`downloads-progress-fill ${isPreparing ? "indeterminate" : ""}`}
                          style={isPreparing ? undefined : { width: `${pct}%` }}
                        />
                      </div>
                    )}
                  </div>
                  <div className="downloads-queue-actions">
                    {isError && (
                      <button
                        type="button"
                        className="downloads-icon-btn"
                        title="Tentar novamente"
                        aria-label={`Tentar baixar novamente: ${item.title}`}
                        onClick={() =>
                          downloadTrack({
                            id: item.id,
                            title: item.title,
                            artist: item.artist,
                            cover: item.cover
                          })
                        }
                      >
                        <RefreshCw size={15} />
                      </button>
                    )}
                    <button
                      type="button"
                      className="downloads-icon-btn"
                      title={isError ? "Remover da fila" : "Cancelar download"}
                      aria-label={`${isError ? "Remover" : "Cancelar"} download: ${item.title}`}
                      onClick={() => cancelDownload(item.id)}
                    >
                      <X size={15} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}

      <div className="tracks-table-container">
        <AsyncState
          loading={downloadsLoading && downloadedTracks.length === 0}
          error={null}
          variant="list"
          label="Carregando downloads locais…"
        />

        {downloadedTracks.length > 0 && (
          <TrackToolbar
            query={query}
            onQuery={setQuery}
            sort={sort}
            onSort={setSort}
            shown={visibleTracks.length}
            total={downloadedTracks.length}
          />
        )}

        {downloadedTracks.length > 0 && visibleTracks.length === 0 && (
          <EmptyState
            icon={SearchX}
            title="Nenhum download encontrado"
            text={`Nada em “${query.trim()}”. Tente outro título, artista ou álbum.`}
          />
        )}

        {downloadedTracks.length > 0 ? (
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
          !downloadsLoading &&
          downloadQueue.length === 0 && (
            <EmptyState
              icon={DownloadCloud}
              title="Nenhuma música baixada ainda"
              text="Use o menu (⋯) de qualquer música, clique em “Baixar” numa playlist ou ative “Baixar ao ouvir” acima."
              action={
                onExplore
                  ? { label: "Explorar músicas", onClick: onExplore }
                  : onBack
                    ? { label: "Voltar ao Início", onClick: onBack }
                    : undefined
              }
            />
          )
        )}
      </div>
    </div>
  );
};
// [FEATURE:DOWNLOADS] FIM
