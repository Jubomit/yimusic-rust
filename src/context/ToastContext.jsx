import React, { createContext, useContext, useState, useCallback, useRef, useMemo } from "react";
import { ToastHost } from "../components/ToastHost";

const ToastContext = createContext({ showToast: () => {} });

const DURATION = 3000;
const MAX_TOASTS = 4;

// Toasts de feedback ao usuário (separado do Dev Error Log)
export const ToastProvider = ({ children }) => {
  const [toasts, setToasts] = useState([]);
  const idRef = useRef(0);

  const dismiss = useCallback((id) => setToasts((prev) => prev.filter((t) => t.id !== id)), []);

  // type: "success" | "error" | "info"
  const showToast = useCallback(
    (message, type = "info") => {
      if (!message) return;
      const id = ++idRef.current;
      setToasts((prev) => [...prev.slice(-(MAX_TOASTS - 1)), { id, message, type }]);
      setTimeout(() => dismiss(id), DURATION);
    },
    [dismiss]
  );

  const value = useMemo(() => ({ showToast }), [showToast]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <ToastHost toasts={toasts} onDismiss={dismiss} />
    </ToastContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useToast = () => useContext(ToastContext);
