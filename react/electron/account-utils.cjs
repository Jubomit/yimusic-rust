// Funções puras da conta (sem Electron): testáveis com `node --test`.

// Premium a partir do menu da conta (web) do Innertube: só assinante vê "Benefícios do Premium"
// (`FEpremium_member_hub` / `/premium_benefits`); quem não assina vê o convite para assinar.
// Devolve true/false, ou undefined quando a resposta não é utilizável (o chamador não deve afirmar "free").
function isPremiumFromAccountMenu(data) {
  if (!data || typeof data !== "object") return undefined;
  let text;
  try {
    text = JSON.stringify(data);
  } catch {
    return undefined;
  }
  // Resposta vazia/sem seções do menu (erro, visitante): não dá para concluir nada
  if (!text || text.length < 1000 || !/compactLinkRenderer|accountItem|multiPageMenu/i.test(text)) return undefined;
  return /premium_member_hub|premium_benefits/i.test(text);
}

// Sessão por cookie que o Google passou a tratar como visitante (cookie vencido sem 401): a consulta de
// conta respondeu, mas sem nome e sem nada pessoal na biblioteca. Só vale com getInfo() respondido de fato
// (erro de parser/rede não prova nada) e só para cookie (OAuth nunca tem biblioteca).
function isSignedOutSession({ isCookie, infoOk, nameFound, playlistsCount, likesCount }) {
  if (!isCookie || !infoOk || nameFound) return false;
  return !(playlistsCount > 0 || likesCount > 0);
}

module.exports = { isPremiumFromAccountMenu, isSignedOutSession };
