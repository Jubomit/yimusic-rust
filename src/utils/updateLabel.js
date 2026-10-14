// Texto do estado do auto-update (Sidebar e Configurações)
export const updateLabel = (status) => {
  switch (status.state) {
    case "checking": return "Verificando...";
    case "available": return `Baixando v${status.version}`;
    case "downloading": return `Baixando ${status.percent ?? 0}%`;
    case "downloaded": return "Pronta para instalar";
    case "not-available": return "Atualizado";
    case "error": return "Erro ao verificar";
    case "disabled": return "Atualização automática inativa";
    default: return "Verificar atualizações";
  }
};
