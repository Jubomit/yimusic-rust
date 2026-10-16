import React, { createContext, useContext, useState, useEffect, useCallback } from "react";
import { devLogger } from "../services/devLogger";

const DevErrorContext = createContext(null);
let toastSeq = 0;

// Só em dev: no Electron o preload expõe onDevError apenas com --yimusic-dev; no navegador, o modo do Vite.
// Em produção um console.error virava toast por cima da PlayerBar.
export const DEV_LOG_ENABLED =
  typeof window !== "undefined" && (window.electronAPI ? !!window.electronAPI.onDevError : import.meta.env.DEV);

export const DevErrorProvider = ({ children }) => {
  const [errors, setErrors] = useState([]);
  const [unreadCount, setUnreadCount] = useState(0);
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [activeFilter, setActiveFilter] = useState("all"); // 'all' | 'frontend' | 'backend'
  const [searchQuery, setSearchQuery] = useState("");
  const [soundEnabled, setSoundEnabled] = useState(devLogger.soundEnabled);
  const [toasts, setToasts] = useState([]);

  // Inicializa o serviço e conecta ouvintes
  useEffect(() => {
    if (!DEV_LOG_ENABLED) return undefined;
    devLogger.init();
    setErrors([...devLogger.errors]);
    setUnreadCount(devLogger.getUnreadCount());

    const unsubscribe = devLogger.subscribe((updatedErrors, newError) => {
      setErrors([...updatedErrors]);
      setUnreadCount(devLogger.getUnreadCount());

      // Se houver um novo erro, exibe um toast de aviso dinâmico
      if (newError) {
        const toastId = `toast-${Date.now()}-${++toastSeq}`; // vários erros no mesmo ms
        setToasts((prev) => [
          ...prev.slice(-3), // Mantém no máximo 4 toasts simultâneos
          { id: toastId, error: newError }
        ]);

        // Auto-remove o toast após 6.5 segundos
        setTimeout(() => {
          setToasts((prev) => prev.filter((t) => t.id !== toastId));
        }, 6500);
      }
    });

    return () => unsubscribe();
  }, []);

  // Atalho de teclado do desenvolvedor: Ctrl + Shift + L para abrir o Dev Error Log
  useEffect(() => {
    if (!DEV_LOG_ENABLED) return undefined;
    const handleKeyDown = (e) => {
      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "l") {
        e.preventDefault();
        setIsModalOpen((prev) => !prev);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  const dismissToast = useCallback((id) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const openDevModal = useCallback(() => {
    setIsModalOpen(true);
    devLogger.markAllAsRead();
    setUnreadCount(0);
  }, []);

  const closeDevModal = useCallback(() => {
    setIsModalOpen(false);
  }, []);

  const clearErrors = useCallback(() => {
    devLogger.clear();
    setErrors([]);
    setUnreadCount(0);
    setToasts([]);
  }, []);

  const toggleSound = useCallback(() => {
    const nextState = !soundEnabled;
    devLogger.setSoundEnabled(nextState);
    setSoundEnabled(nextState);
  }, [soundEnabled]);

  const triggerTestFront = useCallback((msg) => {
    devLogger.testFrontendError(msg);
  }, []);

  const triggerTestBack = useCallback(async (msg) => {
    return await devLogger.testBackendError(msg);
  }, []);

  const openLogFile = useCallback(async () => {
    return await devLogger.openLogFile();
  }, []);

  return (
    <DevErrorContext.Provider
      value={{
        errors,
        unreadCount,
        isModalOpen,
        setIsModalOpen,
        openDevModal,
        closeDevModal,
        activeFilter,
        setActiveFilter,
        searchQuery,
        setSearchQuery,
        toasts,
        dismissToast,
        clearErrors,
        soundEnabled,
        toggleSound,
        triggerTestFront,
        triggerTestBack,
        openLogFile
      }}
    >
      {children}
    </DevErrorContext.Provider>
  );
};

export const useDevError = () => {
  const context = useContext(DevErrorContext);
  if (!context) {
    throw new Error("useDevError deve ser usado dentro de DevErrorProvider");
  }
  return context;
};
