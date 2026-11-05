import { useEffect, useRef, useSyncExternalStore } from "react";

// Valores de alta frequência (posição ~4x/s, espectro ~30x/s) ficam fora do AudioPlayerContext:
// só quem lê estes hooks re-renderiza, não todos os consumidores de useAudioPlayer().
const createLive = (initial) => {
  let value = initial;
  const subs = new Set();
  return {
    get: () => value,
    set: (next) => {
      if (Object.is(next, value)) return;
      value = next;
      subs.forEach((fn) => fn());
    },
    subscribe: (fn) => {
      subs.add(fn);
      return () => subs.delete(fn);
    }
  };
};

export const playbackTime = createLive(0);
export const spectrum = createLive(new Uint8Array(32));

// Estado que as linhas de lista precisam (faixa atual, tocando, curtidas, playlists privadas).
// Cada linha assina só os próprios bits (useTrackFlags): pausar ou curtir uma faixa não re-renderiza as outras.
const EMPTY_SET = new Set();
// [FEATURE:DOWNLOADS] INÍCIO — inclui downloadedSet no snapshot de flags por linha
let rowSnapshot = { currentTrackId: "", isPlaying: false, likedSet: EMPTY_SET, privateSet: EMPTY_SET, downloadedSet: EMPTY_SET };
// [FEATURE:DOWNLOADS] FIM
const rowSubs = new Set();
export const rowState = {
  set: (next) => {
    const prev = rowSnapshot;
    if (
      prev.currentTrackId === next.currentTrackId &&
      prev.isPlaying === next.isPlaying &&
      prev.likedSet === next.likedSet &&
      prev.privateSet === next.privateSet &&
      // [FEATURE:DOWNLOADS] INÍCIO
      prev.downloadedSet === next.downloadedSet
      // [FEATURE:DOWNLOADS] FIM
    ) {
      return;
    }
    rowSnapshot = next;
    rowSubs.forEach((fn) => fn());
  },
  subscribe: (fn) => {
    rowSubs.add(fn);
    return () => rowSubs.delete(fn);
  }
};

export const FLAG_ACTIVE = 1; // é a faixa atual
export const FLAG_PLAYING = 2; // é a faixa atual e está tocando
export const FLAG_LIKED = 4;
export const FLAG_PRIVATE = 8; // playlist privada
// [FEATURE:DOWNLOADS] INÍCIO
export const FLAG_DOWNLOADED = 16; // faixa baixada para reprodução offline
// [FEATURE:DOWNLOADS] FIM

const flagsFor = (id) => {
  const s = rowSnapshot;
  let f = 0;
  if (id === s.currentTrackId) f |= s.isPlaying ? FLAG_ACTIVE | FLAG_PLAYING : FLAG_ACTIVE;
  if (s.likedSet.has(id)) f |= FLAG_LIKED;
  if (s.privateSet.has(id)) f |= FLAG_PRIVATE;
  // [FEATURE:DOWNLOADS] INÍCIO
  if (s.downloadedSet?.has(id)) f |= FLAG_DOWNLOADED;
  // [FEATURE:DOWNLOADS] FIM
  return f;
};

// Bits da faixa/playlist `id`; só re-renderiza quando eles mudam
export const useTrackFlags = (id) => useSyncExternalStore(rowState.subscribe, () => flagsFor(id));

// Posição atual da faixa (segundos)
export const usePlaybackTime = () => useSyncExternalStore(playbackTime.subscribe, playbackTime.get);
// Espectro do player oculto (Uint8Array(32))
export const useSpectrum = () => useSyncExternalStore(spectrum.subscribe, spectrum.get);

// Chama fn(espectro) no máximo uma vez por quadro enquanto active, sem re-render do React:
// fn escreve direto no DOM (refs). Sem trabalho com a janela oculta ou sem dado novo.
export const useSpectrumFrames = (active, fn) => {
  const fnRef = useRef(fn);
  useEffect(() => {
    fnRef.current = fn;
  });
  useEffect(() => {
    if (!active) return undefined;
    // Um quadro por espectro novo, não um laço a cada quadro do monitor (144 Hz rodava mesmo sem dado)
    let raf = 0;
    const tick = () => {
      raf = 0;
      fnRef.current(spectrum.get());
    };
    const schedule = () => {
      if (!raf) raf = requestAnimationFrame(tick);
    };
    const unsub = spectrum.subscribe(schedule);
    schedule();
    return () => {
      cancelAnimationFrame(raf);
      unsub();
    };
  }, [active]);
};
