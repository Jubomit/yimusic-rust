import { useCallback, useEffect, useRef, useState } from "react";
import { pruneLruCache } from "../utils/lruCache";

const TTL_MS = 5 * 60 * 1000;
const MAX_CACHE_ENTRIES = 50; // Teto LRU: sem isso o cache cresce a sessão inteira e pesa na memória do renderer
const cache = new Map(); // key -> { data, at }
const inflight = new Map(); // key -> Promise (consultas iguais em andamento dividem a mesma requisição)
let epoch = 0; // sobe a cada invalidação: respostas de antes dela não entram no cache

const listeners = new Set();

// Esquece o cache sem recarregar nada (ex.: após curtir/descurtir, para a próxima visita buscar dados novos)
// Respostas em andamento que começaram antes (ex.: curtidas pedidas antes de descurtir) são descartadas e refeitas
export const dropYtmCache = (prefix = "") => {
  epoch += 1;
  for (const key of cache.keys()) {
    if (key.startsWith(prefix)) cache.delete(key);
  }
  for (const key of inflight.keys()) {
    if (key.startsWith(prefix)) inflight.delete(key);
  }
};

// Limpa o cache e recarrega todas as consultas ativas (ex.: após trocar de sessão)
export const invalidateYtmCache = (prefix = "") => {
  epoch += 1;
  dropYtmCache(prefix);
  for (const key of inflight.keys()) {
    if (key.startsWith(prefix)) inflight.delete(key);
  }
  listeners.forEach((fn) => fn(prefix));
};

function fetchShared(key, loader) {
  const running = inflight.get(key);
  if (running) return running;
  const startedAt = epoch;
  const promise = loader().then((data) => {
    if (startedAt === epoch) {
      cache.set(key, { data, at: Date.now() });
      pruneLruCache(cache, Date.now(), TTL_MS, MAX_CACHE_ENTRIES);
    }
    return data;
  });
  const clear = () => {
    if (inflight.get(key) === promise) inflight.delete(key);
  };
  promise.then(clear, clear);
  inflight.set(key, promise);
  return promise;
}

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
  const keyRef = useRef(key);
  keyRef.current = key;
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    // Só recarrega as consultas atingidas pela invalidação
    const onInvalidate = (prefix) => {
      if (keyRef.current?.startsWith(prefix)) setNonce((n) => n + 1);
    };
    listeners.add(onInvalidate);
    return () => listeners.delete(onInvalidate);
  }, []);

  useEffect(() => {
    if (!key) {
      setState({ data: null, error: null, loading: false });
      return undefined;
    }
    const cached = cache.get(key);
    if (cached && Date.now() - cached.at < TTL_MS) {
      setState({ data: cached.data, key, error: null, loading: false });
      return undefined;
    }

    let cancelled = false;
    const startedAt = epoch;
    // Trocar de chave não mostra os dados da chave anterior como se fossem desta
    setState((prev) => ({ data: prev.key === key ? prev.data : null, key, error: null, loading: true }));
    fetchShared(key, () => loaderRef.current())
      .then((data) => {
        if (cancelled) return;
        // Houve invalidação durante a consulta: a resposta pode estar velha, busca de novo
        if (startedAt !== epoch) setNonce((n) => n + 1);
        else setState({ data, key, error: null, loading: false });
      })
      .catch((error) => {
        if (!cancelled) setState({ data: null, key, error, loading: false });
      });
    return () => {
      cancelled = true;
    };
  }, [key, nonce]);

  const reload = useCallback(() => {
    if (key) {
      cache.delete(key);
      inflight.delete(key);
    }
    setNonce((n) => n + 1);
  }, [key]);

  const { key: stateKey, ...rest } = state;
  // Chave acabou de mudar: o estado ainda é da anterior até o efeito rodar. Não mostra os dados dela
  // como se fossem desta (título novo com faixas da playlist antiga por um quadro).
  if (key && stateKey !== undefined && stateKey !== key) return { data: null, error: null, loading: true, reload };
  // Recarga com dados na tela (invalidação, desbloqueio): mantém o conteúdo em vez de piscar o skeleton
  return { ...rest, loading: rest.loading && !rest.data, reload };
}
