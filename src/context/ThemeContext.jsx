import React, { createContext, useContext, useEffect, useState, useCallback } from "react";

const KEY = "ytm_theme";
const VALID = ["dark", "light", "auto"];

const readTheme = () => {
  try {
    const v = localStorage.getItem(KEY);
    return VALID.includes(v) ? v : "auto";
  } catch {
    return "auto";
  }
};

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
