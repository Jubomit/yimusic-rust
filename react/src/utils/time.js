// Segundos em m:ss, ou h:mm:ss a partir de 1 hora (posição do player; inválido vira 0:00)
export const formatTime = (secs) => {
  if (!Number.isFinite(secs) || secs < 0) return "0:00";
  const total = Math.floor(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = s < 10 ? `0${s}` : `${s}`;
  if (h > 0) return `${h}:${m < 10 ? "0" : ""}${m}:${ss}`;
  return `${m}:${ss}`;
};

// Duração de faixa em listas (sem dado fica vazio)
export const formatDuration = (secs) => (secs ? formatTime(secs) : "");
