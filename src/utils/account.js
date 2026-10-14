// Validador estrito de sessão do Google para impedir adulteração de estado ou injeções
export const isAccountValid = (acc) => {
  if (!acc || typeof acc !== "object") return false;
  if (acc.isConnected !== true) return false;
  // E-mail é opcional (o Innertube nem sempre o informa), mas se vier precisa ser válido
  if (typeof acc.email !== "string") return false;
  if (acc.email && (!acc.email.includes("@") || !acc.email.includes(".") || acc.email.length < 5)) return false;
  if (typeof acc.name !== "string" || acc.name.trim().length < 2) return false;
  return true;
};
