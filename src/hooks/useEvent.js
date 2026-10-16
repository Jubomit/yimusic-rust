import { useCallback, useLayoutEffect, useRef } from "react";

// Função de identidade estável que sempre chama a versão mais recente de fn (sem closure velha).
// Permite passar callbacks a componentes memoizados sem quebrar o memo a cada render.
export const useEvent = (fn) => {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args) => ref.current(...args), []);
};
