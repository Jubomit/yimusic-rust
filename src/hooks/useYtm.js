import { useCallback, useEffect, useRef, useState } from "react";

const TTL_MS = 5 * 60 * 1000;
const cache = new Map(); // key -> { data, at }

const listeners = new Set();

// Limpa o cache e recarrega todas as consultas ativas (ex.: após trocar de sessão)
export const invalidateYtmCache = (prefix = "") => {
  for (const key of cache.keys()) {
    if (key.startsWith(prefix)) cache.delete(key);
  }
  listeners.forEach((fn) => fn());
};

/**
 * Carrega dados do YouTube Music com cache de 5 min.
 * key === null desativa a consulta (ex.: busca vazia).
 */
export function useYtm(key, loader) {
  const hit = key ? cache.get(key) : null;
  const [state, setState] = useState({
    data: hit && Date.now() - hit.at < TTL_MS ? hit.data : null,
    error: null,
    loading: !!key && !(hit && Date.now() - hit.at < TTL_MS)
  });
  const loaderRef = useRef(loader);
  loaderRef.current = loader;
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    const onInvalidate = () => setNonce((n) => n + 1);
    listeners.add(onInvalidate);
    return () => listeners.delete(onInvalidate);
  }, []);

  useEffect(() => {
    if (!key) {
      setState({ data: null, error: null, loading: false });
      return undefined;
    }
    const cached = cache.get(key);
    if (cached && Date.now() - cached.at < TTL_MS && nonce === 0) {
      setState({ data: cached.data, error: null, loading: false });
      return undefined;
    }

    let cancelled = false;
    setState((prev) => ({ data: prev.data, error: null, loading: true }));
    loaderRef.current()
      .then((data) => {
        cache.set(key, { data, at: Date.now() });
        if (!cancelled) setState({ data, error: null, loading: false });
      })
      .catch((error) => {
        if (!cancelled) setState({ data: null, error, loading: false });
      });
    return () => {
      cancelled = true;
    };
  }, [key, nonce]);

  const reload = useCallback(() => {
    if (key) cache.delete(key);
    setNonce((n) => n + 1);
  }, [key]);

  return { ...state, reload };
}
