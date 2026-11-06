// Validador estrito de sessão do Google para impedir adulteração de estado ou injeções
export const isAccountValid = (acc) => {
  if (!acc || typeof acc !== "object") return false;
  if (acc.isConnected !== true) return false;
  // E-mail é opcional (o Innertube nem sempre o informa), mas se vier precisa ser válido
  if (typeof acc.email !== "string") return false;
  if (acc.email && (!acc.email.includes("@") || !acc.email.includes(".") || acc.email.length < 5)) return false;
  // Nome só precisa ser texto: o Innertube pode devolver vazio ou 1 caractere (nomes curtos, CJK) e isso
  // deixava o login "bem-sucedido" preso na tela de entrada. connectAccount põe um nome padrão se vier vazio.
  if (typeof acc.name !== "string") return false;
  return true;
};
