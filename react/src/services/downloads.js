// [FEATURE:DOWNLOADS] INÍCIO — Serviço frontend de Downloads Offline (ponte segura para window.electronAPI.downloads).
// Caso deseje remover a funcionalidade de Downloads no futuro, apague este arquivo e consulte docs/DOWNLOADS_OFFLINE.md.

export const isDownloadsAvailable = () => typeof window !== "undefined" && Boolean(window.electronAPI?.downloads);

async function call(method, ...args) {
  if (!isDownloadsAvailable()) {
    throw new Error("Downloads offline só estão disponíveis no app desktop (Electron).");
  }
  const res = await window.electronAPI.downloads[method](...args);
  if (!res?.success) {
    throw new Error(res?.error || "Falha na operação de downloads offline.");
  }
  return res.data;
}

export const downloads = {
  list: () => call("list"),
  add: (tracks) => call("add", tracks),
  remove: (id) => call("remove", id),
  cancel: (id) => call("cancel", id),
  clear: () => call("clear"),
  lyrics: (id) => call("lyrics", id),
  exportLyrics: (payload) => call("exportLyrics", payload),
  // #53 (Fase 11): define a cota de espaço em GB (0 = ilimitado); o main devolve {applied}
  setQuota: (gb) => call("setQuota", gb),
  onState: (callback) => (isDownloadsAvailable() ? window.electronAPI.downloads.onState(callback) : () => {})
};

export function formatBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n <= 0) return "0 MB";
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1).replace(".", ",")} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2).replace(".", ",")} GB`;
}
// [FEATURE:DOWNLOADS] FIM

