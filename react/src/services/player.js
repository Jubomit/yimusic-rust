// Ponte com o motor de reprodução (janela oculta do YouTube Music, controlada pelo processo principal).
// O estado volta por eventos: { videoId, playing, currentTime, duration, buffering, ad, ended, error }.

export const isPlayerAvailable = () => typeof window !== "undefined" && !!window.electronAPI?.player;

const api = () => window.electronAPI.player;

export const player = {
  load: async (id, autoplay) => {
    const res = await api().load(id, autoplay);
    if (!res?.success) throw new Error(res?.error || "Falha ao iniciar o player.");
  },
  play: () => api().play(),
  pause: () => api().pause(),
  seek: (seconds) => api().seek(seconds),
  setVolume: (volume) => api().setVolume(volume),
  setEq: (gains) => api().setEq(gains),
  setPreamp: (db) => api().setPreamp?.(db),
  setNormalize: (on) => api().setNormalize?.(on),
  setRate: (rate) => api().setRate?.(rate),
  setCompressor: (on) => api().setCompressor?.(on),
  preload: (id) => api().preload?.(id),
  onState: (callback) => api().onState(callback),
  onSpectrum: (callback) => api().onSpectrum(callback)
};
