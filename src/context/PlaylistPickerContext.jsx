import React, { createContext, useContext, useState, useCallback, useMemo } from "react";
import { AddToPlaylistModal } from "../components/AddToPlaylistModal";

const PlaylistPickerContext = createContext({ openAddToPlaylist: () => {} });

// Seletor "Adicionar à playlist": qualquer tela abre com openAddToPlaylist(track)
export const PlaylistPickerProvider = ({ children }) => {
  const [track, setTrack] = useState(null);

  const openAddToPlaylist = useCallback((t) => {
    if (t?.id) setTrack(t);
  }, []);
  const close = useCallback(() => setTrack(null), []);

  const value = useMemo(() => ({ openAddToPlaylist }), [openAddToPlaylist]);

  return (
    <PlaylistPickerContext.Provider value={value}>
      {children}
      <AddToPlaylistModal track={track} onClose={close} />
    </PlaylistPickerContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useAddToPlaylist = () => useContext(PlaylistPickerContext);
