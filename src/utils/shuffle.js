// Cópia embaralhada (Fisher-Yates; o sort com Math.random() é enviesado)
export const shuffleList = (list) => {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
};
