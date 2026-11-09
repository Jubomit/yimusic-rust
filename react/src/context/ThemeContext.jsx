import React, { createContext, useContext, useEffect, useState, useCallback } from "react";

const KEY = "ytm_theme";
const VALID = ["dark", "light", "auto", "oled", "sunset"];

const readTheme = () => {
  try {
    const v = localStorage.getItem(KEY);
    return VALID.includes(v) ? v : "auto";
  } catch {
    return "auto";
  }
};

// Aplica o tema salvo ao importar o módulo (antes do 1º render): o efeito do provider só roda depois do
// primeiro quadro e o app abria por um instante no tema do sistema.
if (typeof document !== "undefined") document.documentElement.dataset.theme = readTheme();

const ThemeContext = createContext({ theme: "auto", setTheme: () => {} });

export const ThemeProvider = ({ children }) => {
  const [theme, setThemeState] = useState(readTheme);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const setTheme = useCallback((next) => {
    if (!VALID.includes(next)) return;
    setThemeState(next);
    try {
      localStorage.setItem(KEY, next);
    } catch {
      /* sem armazenamento: vale só nesta sessão */
    }
  }, []);

  return <ThemeContext.Provider value={{ theme, setTheme }}>{children}</ThemeContext.Provider>;
};

export const useTheme = () => useContext(ThemeContext);
