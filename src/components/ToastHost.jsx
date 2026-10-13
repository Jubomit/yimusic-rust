import React from "react";
import { CheckCircle2, AlertCircle, Info, X } from "lucide-react";
import "./Toast.css";

const ICONS = { success: CheckCircle2, error: AlertCircle, info: Info };

export const ToastHost = ({ toasts, onDismiss }) => (
  <div className="app-toast-host" role="status" aria-live="polite">
    {toasts.map((t) => {
      const Icon = ICONS[t.type] || Info;
      return (
        <div key={t.id} className={`app-toast app-toast-${t.type}`}>
          <Icon size={16} />
          <span>{t.message}</span>
          <button className="app-toast-close" onClick={() => onDismiss(t.id)} aria-label="Fechar">
            <X size={14} />
          </button>
        </div>
      );
    })}
  </div>
);
