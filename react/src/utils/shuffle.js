// Cópia embaralhada (Fisher-Yates; o sort com Math.random() é enviesado)
export const shuffleList = (list) => {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
};

// Embaralha a fila a partir do índice dado (botão "Embaralhar" da fila): o começo, até a faixa
// atual inclusive, fica intacto (a atual continua tocando no mesmo lugar) e o resto muda de ordem.
// Pura, para testar sem React.
export const shuffleQueueFrom = (list, index) => {
  const at = Math.max(-1, Math.min(Number(index) || 0, list.length - 1));
  return [...list.slice(0, at + 1), ...shuffleList(list.slice(at + 1))];
};
