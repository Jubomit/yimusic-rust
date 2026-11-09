import { useSyncExternalStore } from "react";

// #52 (Fase 9): estado de rede do app (banner de modo offline e badge na PlayerBar).
// navigator.onLine + eventos online/offline do Chromium — no Electron funcionam normalmente
// ao desativar o adaptador/cortar o Wi-Fi. Sem teste real de rede (ping): evita tráfego de
// fundo constante; onLine cobre o caso comum e a faixa baixada toca de todo jeito.
const subscribe = (onStoreChange) => {
  window.addEventListener("online", onStoreChange);
  window.addEventListener("offline", onStoreChange);
  return () => {
    window.removeEventListener("online", onStoreChange);
    window.removeEventListener("offline", onStoreChange);
  };
};

const getSnapshot = () => navigator.onLine;

export const useOnlineStatus = () => useSyncExternalStore(subscribe, getSnapshot);
