// Funções puras da cota de espaço dos Downloads Offline (#53). Sem Electron: testável com node --test
// (tests/downloads-utils.test.cjs).

// Escolhe quais faixas baixadas saem para o total em disco voltar a caber na cota:
// sempre as mais antigas primeiro (downloadedAt; empate desempata pelo id) e jamais as
// protegidas (faixa tocando offline agora, faixa em download ativo).
// Cota 0/negativa = ilimitado: nunca remove. Se nem removendo tudo que é removível caber,
// remove o que der (melhor esforço) — a faixa nova entra por cima.
function planQuotaEviction(params) {
  const { tracks, quotaBytes, protectedIds = [] } = params || {};
  if (!Array.isArray(tracks) || !Number.isFinite(quotaBytes) || quotaBytes <= 0) return [];
  const protect = new Set(Array.isArray(protectedIds) ? protectedIds.filter(Boolean) : []);
  let used = 0;
  for (const t of tracks) used += Number(t?.bytes) || 0;
  if (used <= quotaBytes) return [];
  const removable = tracks
    .filter((t) => t?.id && !protect.has(t.id))
    .sort((a, b) => (Number(a.downloadedAt) || 0) - (Number(b.downloadedAt) || 0) || String(a.id).localeCompare(String(b.id)));
  const remove = [];
  for (const t of removable) {
    if (used <= quotaBytes) break;
    remove.push(t.id);
    used -= Number(t.bytes) || 0;
  }
  return remove;
}

module.exports = { planQuotaEviction };
