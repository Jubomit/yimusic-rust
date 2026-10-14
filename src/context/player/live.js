import { useSyncExternalStore } from "react";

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

// Posição atual da faixa (segundos)
export const usePlaybackTime = () => useSyncExternalStore(playbackTime.subscribe, playbackTime.get);
// Espectro do player oculto (Uint8Array(32))
export const useSpectrum = () => useSyncExternalStore(spectrum.subscribe, spectrum.get);
