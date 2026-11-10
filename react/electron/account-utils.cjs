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

// A biblioteca do YT Music de um visitante vem como `ItemSection` (login pedido) no lugar de Grid/MusicShelf;
// o youtubei.js lança "Expected node of any type Grid, MusicShelf, got ItemSection". Medido com cookie
// vencido: getInfo() falha ("Page contents not found") e a biblioteca lança isso. Conta real nunca.
function isGuestLibraryError(err) {
  return /got ItemSection/i.test(String(err?.message || ""));
}

// Cookie que o Google passou a tratar como visitante (vencido, sem 401). Exige o sinal específico da
// biblioteca de visitante; nome ausente sozinho (parser do getInfo quebrado) ou biblioteca vazia/lenta
// NÃO bastam (derrubavam conta válida). Só cookie (OAuth nunca tem biblioteca).
function isSignedOutSession({ isCookie, nameFound, libraryGuestPage, playlistsCount, likesCount }) {
  if (!isCookie || !libraryGuestPage || nameFound) return false;
  return !(playlistsCount > 0 || likesCount > 0);
}

module.exports = { isPremiumFromAccountMenu, isGuestLibraryError, isSignedOutSession };
