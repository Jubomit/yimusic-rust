// Ids de sistema que a biblioteca devolve como "playlist" mas já têm tela própria no app
// (LM = Músicas Curtidas, SE = Episódios para mais tarde)
const SYSTEM_IDS = new Set(["LM", "SE"]);

export const isSystemPlaylist = (pl) => !!pl && SYSTEM_IDS.has(pl.id);

// Playlists que o usuário cria/salva (aceitam faixas): exclui álbuns, mixes (RD) e itens de sistema
export const isUserPlaylist = (pl) => !!pl && pl.kind === "playlist" && /^PL/.test(pl.id);
