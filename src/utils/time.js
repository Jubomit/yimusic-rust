// Segundos em m:ss (posição do player; inválido vira 0:00)
export const formatTime = (secs) => {
  if (!Number.isFinite(secs) || secs < 0) return "0:00";
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${m}:${s < 10 ? "0" : ""}${s}`;
};

// Duração de faixa em listas (sem dado fica vazio)
export const formatDuration = (secs) => (secs ? formatTime(secs) : "");
