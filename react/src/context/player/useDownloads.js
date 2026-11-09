// [FEATURE:DOWNLOADS] INÍCIO — Hook de estado dos Downloads Offline (lista, fila de progresso, ações e auto-cache).
// Caso deseje remover a funcionalidade de Downloads no futuro, apague este arquivo e consulte docs/DOWNLOADS_OFFLINE.md.
import { useState, useEffect, useMemo, useRef } from "react";
import { downloads, isDownloadsAvailable } from "../../services/downloads";
import { AUTO_DOWNLOAD_KEY, loadQuotaGB, readJson, writeJson } from "./storage";
import { useEvent } from "../../hooks/useEvent";

const EMPTY_STATE = { tracks: [], queue: [], totalBytes: 0 };

export const useDownloads = ({ enabled, showToast }) => {
  const [state, setState] = useState(EMPTY_STATE);
  const [loading, setLoading] = useState(() => isDownloadsAvailable());
  const [autoDownload, setAutoDownloadState] = useState(() => readJson(AUTO_DOWNLOAD_KEY) === true);

  // Eventos de progresso chegam até ~8×/s por faixa em baixa (o main já limita a 120 ms) e cada um
  // re-renderizava a árvore inteira. Commit de progresso no máx. 1×/500 ms (sempre com o último
  // estado recebido); transições estruturais (item entrou/saiu da fila, mudou de status/erro/retry,
  // biblioteca ou cota mudou) commitam na hora. Flush pendente no cleanup: nada se perde.
  const committedRef = useRef(state);
  const pendingRef = useRef(null);
  const pendingTimerRef = useRef(null);
  // Assinatura estrutural: tudo menos receivedBytes/progress/retryInSeconds (progresso puro)
  const structural = (s) =>
    `${s.totalBytes}|${s.tracks.map((t) => t.id).join(",")}|${s.queue
      .map((q) => `${q.id}:${q.status}:${q.error ? 1 : 0}:${q.retrying ? 1 : 0}:${q.retryAttempt}`)
      .join(",")}`;
  const commit = (next) => {
    if (pendingTimerRef.current) {
      clearTimeout(pendingTimerRef.current);
      pendingTimerRef.current = null;
    }
    pendingRef.current = null;
    committedRef.current = next;
    setState(next);
  };
  const flushPending = () => {
    if (pendingRef.current) commit(pendingRef.current);
  };

  const setAutoDownload = useEvent((val) => {
    const next = Boolean(val);
    setAutoDownloadState(next);
    writeJson(AUTO_DOWNLOAD_KEY, next);
  });

  // #53 (Fase 11): aplica a cota salva no main logo no boot (o motor nasce com o padrão de 10 GB).
  // Mesmo gate da lista: com o app bloqueado o canal recusa, e ao desbloquear reaplica.
  useEffect(() => {
    if (!enabled || !isDownloadsAvailable()) return undefined;
    downloads.setQuota(loadQuotaGB()).catch(() => {});
    return undefined;
  }, [enabled]);

  useEffect(() => {
    if (!enabled || !isDownloadsAvailable()) return undefined;
    let active = true;
    downloads
      .list()
      .then((data) => {
        if (active && data) commit(data);
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoading(false);
      });

    const unsub = downloads.onState((next) => {
      if (!active || !next) return;
      if (structural(next) !== structural(committedRef.current)) {
        commit(next); // transição (started/finished/error/removed...): commit imediato
        return;
      }
      // Só progresso (bytes/percentual): guarda e commita no máx. 1×/500 ms com o estado mais recente
      pendingRef.current = next;
      if (!pendingTimerRef.current) {
        pendingTimerRef.current = setTimeout(flushPending, 500);
      }
    });
    return () => {
      active = false;
      unsub?.(); // sem mais eventos: o flush abaixo commita o último estado recebido
      flushPending();
    };
  }, [enabled]);

  const downloadedSet = useMemo(() => new Set(state.tracks.map((t) => t.id)), [state.tracks]);
  const queuedSet = useMemo(() => new Set(state.queue.map((q) => q.id)), [state.queue]);

  const isDownloaded = useEvent((id) => Boolean(id && downloadedSet.has(id)));
  const isQueued = useEvent((id) => Boolean(id && queuedSet.has(id)));

  const downloadTrack = useEvent(async (track, { silent = false } = {}) => {
    if (!isDownloadsAvailable() || !track?.id) return false;
    if (downloadedSet.has(track.id)) {
      if (!silent) showToast("Esta música já está baixada", "info");
      return false;
    }
    try {
      const res = await downloads.add(track);
      if (res?.state) commit(res.state);
      if (!silent) {
        if (res?.added > 0) showToast(`Baixando “${track.title}” para ouvir offline`, "info");
        else showToast("Já está na fila de downloads", "info");
      }
      return res?.added > 0;
    } catch (err) {
      if (!silent) showToast(err?.message || "Não foi possível iniciar o download", "error");
      return false;
    }
  });

  const downloadTracks = useEvent(async (tracksList, label = "playlist") => {
    if (!isDownloadsAvailable() || !Array.isArray(tracksList) || tracksList.length === 0) return 0;
    try {
      const res = await downloads.add(tracksList.slice(0, 200));
      if (res?.state) commit(res.state);
      if (res?.added > 0) {
        showToast(
          `${res.added} música${res.added > 1 ? "s" : ""} de ${label} adicionada${res.added > 1 ? "s" : ""} aos downloads`,
          "success"
        );
      } else {
        showToast("Todas as músicas já estão baixadas ou na fila", "info");
      }
      return res?.added || 0;
    } catch (err) {
      showToast(err?.message || "Não foi possível enfileirar os downloads", "error");
      return 0;
    }
  });

  const removeDownload = useEvent(async (id, title = "") => {
    if (!isDownloadsAvailable() || !id) return false;
    try {
      const res = await downloads.remove(id);
      if (res?.state) commit(res.state);
      showToast(title ? `“${title}” removida dos downloads` : "Download removido", "info");
      return true;
    } catch (err) {
      showToast(err?.message || "Não foi possível remover o download", "error");
      return false;
    }
  });

  const cancelDownload = useEvent(async (id = "all") => {
    if (!isDownloadsAvailable()) return false;
    try {
      const res = await downloads.cancel(id);
      if (res?.state) commit(res.state);
      if (id === "all") showToast("Fila de downloads cancelada", "info");
      return true;
    } catch {
      return false;
    }
  });

  const clearAllDownloads = useEvent(async () => {
    if (!isDownloadsAvailable()) return false;
    try {
      const res = await downloads.clear();
      if (res?.state) commit(res.state);
      showToast("Todos os downloads offline foram removidos", "info");
      return true;
    } catch (err) {
      showToast(err?.message || "Não foi possível limpar os downloads", "error");
      return false;
    }
  });

  return {
    downloadedTracks: state.tracks,
    downloadQueue: state.queue,
    downloadsTotalBytes: state.totalBytes,
    downloadsLoading: loading,
    downloadedSet,
    queuedSet,
    autoDownload,
    setAutoDownload,
    isDownloaded,
    isQueued,
    downloadTrack,
    downloadTracks,
    removeDownload,
    cancelDownload,
    clearAllDownloads
  };
};
// [FEATURE:DOWNLOADS] FIM

