// Ponte com a integração do Windows (electron/desktop.cjs): item de inicialização do sistema
// e notificação nativa de faixa. Os canais de reprodução/bandeja (setPlayback/setPrefs/onMediaAction)
// continuam sendo usados direto de window.electronAPI.desktop em AudioPlayerContext/useDesktopPrefs.

const api = () => window.electronAPI?.desktop;

export const isDesktopIntegrationAvailable = () => typeof window !== "undefined" && !!api()?.getLoginItem;

const normalize = (r) =>
  r && typeof r === "object"
    ? { supported: r.supported === true, enabled: r.enabled === true, minimized: r.minimized === true }
    : { supported: false, enabled: false, minimized: false };

// #67: estado real do item de login no registro do Windows ({supported, enabled, minimized})
export const getLoginItem = async () => {
  if (!isDesktopIntegrationAvailable()) return { supported: false, enabled: false, minimized: false };
  return normalize(await api().getLoginItem());
};

// #67: liga/desliga "Iniciar com o Windows" (+ "Iniciar minimizado") e devolve o estado do registro
export const setLoginItem = async (enabled, minimized) => {
  if (!isDesktopIntegrationAvailable()) return { supported: false, enabled: false, minimized: false };
  return normalize(await api().setLoginItem(enabled === true, minimized === true));
};

// #78: empurra título/artista/capa da faixa nova; o main mostra a notificação só com a janela desfocada
export const notifyTrack = (track) => {
  api()?.notifyTrack?.({ title: track?.title, artist: track?.artist, cover: track?.cover });
};
