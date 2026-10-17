import React from "react";
import { useDevError } from "../../context/DevErrorContext";
import { Bug, AlertTriangle } from "lucide-react";

export const DevErrorFloatingBadge = () => {
  const { errors, unreadCount, openDevModal } = useDevError();
  const totalErrors = errors.length;
  const hasErrors = totalErrors > 0;

  return (
    <div
      className={`dev-error-floating-pill ${hasErrors ? "has-errors" : ""}`}
      onClick={openDevModal}
      title={`Painel Dev Error Log (${totalErrors} erros registrados) - Atalho: Ctrl+Shift+L`}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault(); // Espaço não rola a página nem chega ao atalho de play/pause
          e.stopPropagation();
          openDevModal();
        }
      }}
    >
      <div className="dev-pill-icon-wrap">
        {hasErrors ? <AlertTriangle size={13} /> : <Bug size={13} />}
      </div>

      <span className="dev-pill-dot"></span>

      <span>
        {hasErrors ? `Dev Log (${totalErrors})` : "Dev Log: OK"}
      </span>

      {unreadCount > 0 && (
        <span className="dev-pill-count" title={`${unreadCount} erros não visualizados`}>
          {unreadCount > 99 ? "99+" : unreadCount}
        </span>
      )}
    </div>
  );
};
