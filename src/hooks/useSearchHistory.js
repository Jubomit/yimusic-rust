import { useCallback, useState } from "react";
import { SEARCH_HISTORY_KEY, readStringArray, writeJson, removeKeys } from "../context/player/storage";

const MAX_HISTORY = 8;

// Buscas recentes (só local; apagadas em logout/pânico por clearLocalUserData)
export const useSearchHistory = () => {
  const [history, setHistory] = useState(() => readStringArray(SEARCH_HISTORY_KEY).slice(0, MAX_HISTORY));

  const remember = useCallback((term) => {
    const clean = typeof term === "string" ? term.trim().slice(0, 100) : "";
    if (clean.length < 2) return;
    setHistory((prev) => {
      if (prev[0]?.toLowerCase() === clean.toLowerCase()) return prev;
      const next = [clean, ...prev.filter((t) => t.toLowerCase() !== clean.toLowerCase())].slice(0, MAX_HISTORY);
      writeJson(SEARCH_HISTORY_KEY, next);
      return next;
    });
  }, []);

  const clear = useCallback(() => {
    removeKeys(SEARCH_HISTORY_KEY);
    setHistory([]);
  }, []);

  return { history, remember, clear };
};
