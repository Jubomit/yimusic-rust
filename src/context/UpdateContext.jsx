import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";

const UpdateContext = createContext(null);

const api = () => (typeof window !== "undefined" ? window.electronAPI : null);

export const UpdateProvider = ({ children }) => {
  const [version, setVersion] = useState("");
  const [status, setStatus] = useState({ state: "disabled" });

  useEffect(() => {
    const electron = api();
    if (!electron?.getAppVersion) return undefined;
    let cancelled = false;
    electron
      .getAppVersion()
      .then((res) => {
        if (cancelled || !res) return;
        setVersion(res.version);
        setStatus(res.status);
      })
      .catch(() => {});
    const unsubscribe = electron.onUpdateStatus?.(setStatus);
    return () => {
      cancelled = true;
      unsubscribe?.();
    };
  }, []);

  const checkForUpdates = useCallback(() => api()?.checkForUpdates?.().catch(() => {}), []);
  const installUpdate = useCallback(() => api()?.installUpdate?.().catch(() => {}), []);

  const value = useMemo(
    () => ({ version, status, checkForUpdates, installUpdate }),
    [version, status, checkForUpdates, installUpdate]
  );

  return <UpdateContext.Provider value={value}>{children}</UpdateContext.Provider>;
};

export const useUpdate = () => {
  const ctx = useContext(UpdateContext);
  if (!ctx) throw new Error("useUpdate deve ser usado dentro de UpdateProvider");
  return ctx;
};
