// Formata e copia erros do Dev Error Log (texto completo: origem, tipo, data, mensagem, stack e extra)

const safeJson = (value) => {
  const seen = new WeakSet();
  try {
    return JSON.stringify(
      value,
      (_key, v) => {
        if (typeof v === "object" && v !== null) {
          if (seen.has(v)) return "[circular]";
          seen.add(v);
        }
        return v;
      },
      2
    );
  } catch {
    return String(value);
  }
};

const formatDate = (timestamp) => {
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime()) ? String(timestamp ?? "") : `${date.toLocaleString("pt-BR")} (${date.toISOString()})`;
};

export const formatDevError = (error) => {
  if (!error) return "";
  const lines = [
    `[DEV ERROR] [${error.source || "?"}] [${error.type || "Error"}]`,
    `Data: ${formatDate(error.timestamp)}`,
    `Mensagem: ${error.message ?? ""}`
  ];
  if (error.stack) lines.push("", "Stack:", String(error.stack));
  if (error.extra != null) lines.push("", "Extra:", safeJson(error.extra));
  return lines.join("\n") + "\n";
};

export const formatDevErrorReport = (errors) => {
  const header = [
    "# DEV ERROR LOG REPORT",
    `Gerado em: ${new Date().toLocaleString("pt-BR")}`,
    `Ambiente: ${navigator.userAgent}`,
    `Total de erros: ${errors.length}`
  ].join("\n");
  const body = errors.map((e, idx) => `### ${idx + 1}.\n${formatDevError(e)}`).join("\n---\n\n");
  return `${header}\n\n${body}`;
};

// navigator.clipboard falha sem foco no documento; cai para execCommand
export const copyText = async (text) => {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      return ok;
    } catch {
      return false;
    }
  }
};
