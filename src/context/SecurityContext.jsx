import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { invalidateYtmCache } from "../hooks/useYtm";

// Estado do bloqueio local (PIN) e preferências de privacidade. A fonte da verdade é o processo principal:
// o PIN nunca fica no renderer e o main recusa os canais IPC de dados enquanto o app está bloqueado.
const SecurityContext = createContext(null);

const api = () => (typeof window !== "undefined" ? window.electronAPI?.security : null);

const INITIAL = {
  ready: false,
  locked: false,
  hasPin: false,
  autoLockMinutes: 0,
  autoLockOptions: [0, 1, 5, 15, 30, 60],
  lyricsExternal: true,
  unreadable: false,
  pinMin: 6,
  pinMax: 32
};

export const SecurityProvider = ({ children }) => {
  const [state, setState] = useState(INITIAL);

  const merge = useCallback((next) => setState((prev) => ({ ...prev, ...next, ready: true })), []);

  useEffect(() => {
    const security = api();
    if (!security) {
      setState((prev) => ({ ...prev, ready: true }));
      return undefined;
    }
    let cancelled = false;
    security
      .getState()
      .then((s) => !cancelled && merge(s))
      // Sem resposta do main não dá para saber se há PIN: falha fechada (a tela oferece tentar de novo / purga)
      .catch(() => !cancelled && setState((prev) => ({ ...prev, ready: true, locked: true, unreadable: true })));
    const unsubscribe = security.onLockChange((locked) => {
      setState((prev) => ({ ...prev, locked }));
      if (!locked) invalidateYtmCache(); // consultas que falharam durante o bloqueio são refeitas
    });
    return () => {
      cancelled = true;
      unsubscribe?.();
    };
  }, [merge]);

  // Enquanto bloqueado, o app inteiro fica inerte (sem foco, cliques ou leitores de tela)
  useEffect(() => {
    const root = document.getElementById("root");
    if (!root) return undefined;
    root.inert = state.locked;
    return () => {
      root.inert = false;
    };
  }, [state.locked]);

  const run = useCallback(
    async (fn) => {
      try {
        const res = await fn();
        if (res?.state) merge(res.state);
        return res || { success: false, error: "Sem resposta." };
      } catch (err) {
        return { success: false, error: err?.message || "Falha na comunicação." };
      }
    },
    [merge]
  );

  const actions = useMemo(
    () => ({
      refresh: () => run(async () => ({ success: true, state: await api().getState() })),
      lock: () => run(() => api().lock()),
      unlock: async (pin) => {
        const res = await run(() => api().unlock(pin));
        if (res.success) setState((prev) => ({ ...prev, locked: false }));
        return res;
      },
      setPin: (pin, currentPin) => run(() => api().setPin(pin, currentPin)),
      removePin: (currentPin) => run(() => api().removePin(currentPin)),
      setAutoLock: (minutes, currentPin) => run(() => api().setAutoLock(minutes, currentPin)),
      retryLoad: () => run(() => api().retryLoad()),
      // Só com security.enc ilegível o main aceita a purga com o app bloqueado
      panicPurge: () => run(() => window.electronAPI.panicPurge()),
      setLyricsExternal: (enabled) => run(() => api().setLyricsExternal(enabled))
    }),
    [run]
  );

  const value = useMemo(() => ({ ...state, available: !!api(), ...actions }), [state, actions]);

  return <SecurityContext.Provider value={value}>{children}</SecurityContext.Provider>;
};

export const useSecurity = () => {
  const ctx = useContext(SecurityContext);
  if (!ctx) throw new Error("useSecurity deve ser usado dentro de SecurityProvider");
  return ctx;
};
