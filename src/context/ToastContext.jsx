import React, { createContext, useContext, useState, useCallback, useRef, useMemo } from "react";
import { ToastHost } from "../components/ToastHost";

const ToastContext = createContext({ showToast: () => {} });

const DURATION = 3000;
const DURATION_WITH_ACTION = 6000;
const MAX_TOASTS = 4;

// Toasts de feedback ao usuário (separado do Dev Error Log)
export const ToastProvider = ({ children }) => {
  const [toasts, setToasts] = useState([]);
  const idRef = useRef(0);
  const timersRef = useRef(new Map()); // id -> { timer, ms }

  const dismiss = useCallback((id) => {
    clearTimeout(timersRef.current.get(id)?.timer);
    timersRef.current.delete(id);
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const arm = useCallback(
    (id, ms) => {
      clearTimeout(timersRef.current.get(id)?.timer);
      timersRef.current.set(id, { timer: setTimeout(() => dismiss(id), ms), ms });
    },
    [dismiss]
  );

  // Mouse em cima: o toast fica até o mouse sair
  const pause = useCallback((id) => clearTimeout(timersRef.current.get(id)?.timer), []);
  const resume = useCallback(
    (id) => {
      const entry = timersRef.current.get(id);
      if (entry) arm(id, entry.ms);
    },
    [arm]
  );

  // type: "success" | "error" | "info"; action opcional { label, onClick } (ex.: Desfazer)
  const showToast = useCallback(
    (message, type = "info", action = null) => {
      if (!message) return;
      const id = ++idRef.current;
      setToasts((prev) => [...prev.slice(-(MAX_TOASTS - 1)), { id, message, type, action }]);
      arm(id, action ? DURATION_WITH_ACTION : DURATION);
    },
    [arm]
  );

  const value = useMemo(() => ({ showToast }), [showToast]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <ToastHost toasts={toasts} onDismiss={dismiss} onPause={pause} onResume={resume} />
    </ToastContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useToast = () => useContext(ToastContext);
