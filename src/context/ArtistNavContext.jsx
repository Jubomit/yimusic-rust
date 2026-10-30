import React, { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef } from "react";

// Abrir o perfil de um artista de qualquer componente (linha de faixa, PlayerBar, menu ⋯...) sem passar props:
// quem sabe navegar (MainApp) registra o tratador com useArtistOpener(fn); os demais chamam openArtist({id, name}).
const ArtistNavContext = createContext({ openArtist: () => {}, register: () => {} });

export const ArtistNavProvider = ({ children }) => {
  const handlerRef = useRef(null);
  const openArtist = useCallback((artist) => {
    if (artist?.id) handlerRef.current?.(artist);
  }, []);
  const register = useCallback((fn) => {
    handlerRef.current = fn;
  }, []);
  const value = useMemo(() => ({ openArtist, register }), [openArtist, register]);
  return <ArtistNavContext.Provider value={value}>{children}</ArtistNavContext.Provider>;
};

// eslint-disable-next-line react-refresh/only-export-components
export const useOpenArtist = () => useContext(ArtistNavContext).openArtist;

// Registra uma vez e chama sempre a versão atual de fn (fn nova a cada render não re-registra)
// eslint-disable-next-line react-refresh/only-export-components
export const useArtistOpener = (fn) => {
  const { register } = useContext(ArtistNavContext);
  const fnRef = useRef(fn);
  useLayoutEffect(() => {
    fnRef.current = fn;
  });
  useEffect(() => {
    register((artist) => fnRef.current?.(artist));
    return () => register(null);
  }, [register]);
};
