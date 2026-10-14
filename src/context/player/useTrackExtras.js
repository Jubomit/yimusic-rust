import { useState, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { ytm, isYtmAvailable } from "../../services/ytm";

// Cores do tema vindas da capa (extraídas no main). Enquanto carrega ou se falhar, vale a cor da faixa.
export const useCoverTheme = (track) => {
  const [coverTheme, setCoverTheme] = useState({ cover: "", color: "", secondaryColor: "" });

  useEffect(() => {
    const cover = track.cover;
    if (!cover || !isYtmAvailable()) return undefined;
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
    ytm
      .lyrics(trackRef.current)
      .then((res) => {
        if (!cancelled) setState({ id, lines: res.lines || [], synced: !!res.synced });
      })
      .catch(() => {
        if (!cancelled) setState({ id, lines: [], synced: false });
      });
    return () => {
      cancelled = true;
    };
  }, [id, available]);

  const ready = available && state.id === id;
  return {
    lyrics: ready ? state.lines : [],
    lyricsSynced: ready && state.synced,
    lyricsLoading: available && !ready
  };
};
