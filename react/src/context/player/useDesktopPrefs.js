import { useEffect, useState } from "react";
import { DESKTOP_PREFS_KEY, readJson, writeJson } from "./storage";

const DEFAULTS = {
  closeToTray: false,
  taskbarProgress: true,
  // #67: item de inicialização do Windows (espelho do registro; o estado real vem de settings:get-login-item)
  startWithWindows: false,
  startMinimized: false,
  // #78: notificação nativa na troca de faixa (opt-in, padrão desligado)
  desktopNotifications: false
};

const load = () => {
  const p = readJson(DESKTOP_PREFS_KEY);
  const prefs = { ...DEFAULTS };
  if (p && typeof p === "object") {
    for (const k of Object.keys(DEFAULTS)) if (typeof p[k] === "boolean") prefs[k] = p[k];
  }
  return prefs;
};

// Preferências do app no Windows (fechar para a bandeja, progresso no ícone da barra de tarefas,
// iniciar com o Windows #67, notificação de faixa #78). São do computador, não da conta: ficam no
// logout. O main recebe a cópia a cada mudança (o item de login em si vive no registro do Windows).
export const useDesktopPrefs = () => {
  const [desktopPrefs, setDesktopPrefs] = useState(load);

  useEffect(() => {
    window.electronAPI?.desktop?.setPrefs(desktopPrefs);
  }, [desktopPrefs]);

  const setDesktopPref = (key, value) => {
    if (!(key in DEFAULTS) || typeof value !== "boolean") return;
    setDesktopPrefs((prev) => {
      const next = { ...prev, [key]: value };
      writeJson(DESKTOP_PREFS_KEY, next);
      return next;
    });
  };

  return { desktopPrefs, setDesktopPref };
};
