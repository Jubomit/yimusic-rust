import React, { createContext, useContext, useState, useCallback, useEffect, useMemo } from "react";
import { AddToPlaylistModal } from "../components/AddToPlaylistModal";
import { useAudioPlayer } from "./AudioPlayerContext";
import { isAccountValid } from "../utils/account";
import { useSecurity } from "./SecurityContext";

const PlaylistPickerContext = createContext({ openAddToPlaylist: () => {} });

// Seletor "Adicionar à playlist": qualquer tela abre com openAddToPlaylist(track)
export const PlaylistPickerProvider = ({ children }) => {
  const [track, setTrack] = useState(null);
  const { userAccount } = useAudioPlayer();
  const { locked } = useSecurity();
  const sessionOk = isAccountValid(userAccount);

  // Logout, sessão revogada ou bloqueio fecham o seletor (ele não pode ficar sobre o login nem a tela de PIN)
  useEffect(() => {
    if (!sessionOk || locked) setTrack(null);
  }, [sessionOk, locked]);

  const openAddToPlaylist = useCallback((t) => {
    if (t?.id) setTrack(t);
  }, []);
  const close = useCallback(() => setTrack(null), []);

  const value = useMemo(() => ({ openAddToPlaylist }), [openAddToPlaylist]);

  return (
    <PlaylistPickerContext.Provider value={value}>
      {children}
      {/* key: cada faixa abre o seletor do zero (duplicata/novo nome da faixa anterior não sobram) */}
      <AddToPlaylistModal key={track?.id ?? "closed"} track={track} onClose={close} />
    </PlaylistPickerContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useAddToPlaylist = () => useContext(PlaylistPickerContext);
