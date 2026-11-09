import { useState, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { ytm, isYtmAvailable } from "../../services/ytm";
// [FEATURE:DOWNLOADS] INÍCIO
import { downloads, isDownloadsAvailable } from "../../services/downloads";
// [FEATURE:DOWNLOADS] FIM

// Cores do tema vindas da capa (extraídas no main). Enquanto carrega ou se falhar, vale a cor da faixa.
export const useCoverTheme = (track) => {
  const [coverTheme, setCoverTheme] = useState({ cover: "", color: "", secondaryColor: "" });

  useEffect(() => {
    const cover = track.cover;
    // [FEATURE:DOWNLOADS] INÍCIO — capas locais yimusic-media: já trazem color/secondaryColor salvas em index.json
    if (!cover || cover.startsWith("yimusic-media:") || !isYtmAvailable()) return undefined;
    // [FEATURE:DOWNLOADS] FIM
    let cancelled = false;
    ytm
      .coverColor(cover)
      .then((res) => {
        if (!cancelled && res?.color) setCoverTheme({ cover, color: res.color, secondaryColor: res.secondaryColor });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [track.cover]);

  return useMemo(
    () =>
      coverTheme.cover && coverTheme.cover === track.cover
        ? { ...track, color: coverTheme.color, secondaryColor: coverTheme.secondaryColor }
        : track,
    [track, coverTheme]
  );
};

// Letras da faixa (sincronizadas via LRCLIB, ou texto simples do YouTube Music).
// "Carregando" é derivado: o estado guardado pertence a outra faixa.
// Array vazio com identidade estável: um literal [] novo por render derrubaria a comparação rasa
// do useStableValue (AudioPlayerContext) e recriaria o valor do provider a cada render sem letra.
const EMPTY_LINES = [];

export const useLyrics = (track) => {
  const [state, setState] = useState({ id: "", lines: [], synced: false });
  const trackRef = useRef(track);
  useLayoutEffect(() => {
    trackRef.current = track;
  });

  const id = track.id;
  const available = !!id && isYtmAvailable();

  useEffect(() => {
    if (!available) return undefined;
    let cancelled = false;
    // [FEATURE:DOWNLOADS] INÍCIO — prioriza letra salva localmente para funcionar 100% offline
    (async () => {
      if (isDownloadsAvailable()) {
        try {
          const cached = await downloads.lyrics(id);
          if (cancelled) return;
          if (cached?.lines?.length > 0) {
            setState({ id, lines: cached.lines, synced: !!cached.synced });
            return;
          }
        } catch {
          /* segue para consulta online */
        }
      }
      try {
        const res = await ytm.lyrics(trackRef.current);
        if (!cancelled) setState({ id, lines: res.lines || [], synced: !!res.synced });
      } catch {
        if (!cancelled) setState({ id, lines: [], synced: false });
      }
    })();
    // [FEATURE:DOWNLOADS] FIM
    return () => {
      cancelled = true;
    };
  }, [id, available]);

  const ready = available && state.id === id;
  return {
    lyrics: ready ? state.lines : EMPTY_LINES,
    lyricsSynced: ready && state.synced,
    lyricsLoading: available && !ready
  };
};
