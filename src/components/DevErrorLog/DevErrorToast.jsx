import React, { useState } from "react";
import { useDevError } from "../../context/DevErrorContext";
import { AlertTriangle, Terminal, X, ExternalLink, Copy, Check } from "lucide-react";
import { copyText, formatDevError } from "./copyError";

export const DevErrorToast = () => {
  const { toasts, dismissToast, openDevModal } = useDevError();
  const [copiedId, setCopiedId] = useState(null);

  const handleCopy = async (id, error) => {
    if (!(await copyText(formatDevError(error)))) return;
    setCopiedId(id);
    setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 2000);
  };

  if (!toasts || toasts.length === 0) return null;

  return (
    <div className="dev-toasts-container" aria-live="polite">
      {toasts.map(({ id, error }) => {
        const isBackend = error.source === "BACKEND";
        const formattedTime = new Date(error.timestamp).toLocaleTimeString("pt-BR", {
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit"
        });

        return (
          <div 
            key={id} 
            className={`dev-toast-card ${isBackend ? "backend" : "frontend"}`}
            role="alert"
          >
            <div className="dev-toast-header">
              <div className="dev-toast-badges">
                <span className={`dev-source-tag ${isBackend ? "backend" : "frontend"}`}>
                  {isBackend ? <Terminal size={10} /> : <AlertTriangle size={10} />}
                  {error.source}
                </span>
                <span className="dev-toast-type">{error.type}</span>
              </div>
              <span className="dev-toast-time">{formattedTime}</span>
              <button 
                className="dev-toast-close"
                onClick={() => dismissToast(id)}
                title="Fechar notificação"
              >
                <X size={13} />
              </button>
            </div>

            <div className="dev-toast-message">
              {error.message}
            </div>

            <div className="dev-toast-actions">
              <button
                className="dev-toast-btn"
                onClick={() => handleCopy(id, error)}
                title="Copiar o erro completo (mensagem, stack e extra)"
              >
                {copiedId === id ? <Check size={12} /> : <Copy size={12} />}
                <span>{copiedId === id ? "Copiado" : "Copiar erro"}</span>
              </button>
              <button
                className="dev-toast-btn"
                onClick={() => {
                  dismissToast(id);
                  openDevModal();
                }}
              >
                <ExternalLink size={12} />
                <span>Ver no Dev Log</span>
              </button>
            </div>

            <div className="dev-toast-progress-bar"></div>
          </div>
        );
      })}
    </div>
  );
};
