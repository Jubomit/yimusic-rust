import React, { createContext, useContext, useState, useCallback, useEffect, useMemo } from "react";
import { AddToPlaylistModal } from "../components/AddToPlaylistModal";
import { ReplaceTrackModal } from "../components/ReplaceTrackModal";
import { useAudioPlayer } from "./AudioPlayerContext";
import { isAccountValid } from "../utils/account";
import { useSecurity } from "./SecurityContext";

const PlaylistPickerContext = createContext({ openAddToPlaylist: () => {}, openReplaceTrack: () => {} });

// Seletor "Adicionar à playlist": qualquer tela abre com openAddToPlaylist(track)
// "Substituir música": openReplaceTrack(track, { playlistId }) numa playlist editável
export const PlaylistPickerProvider = ({ children }) => {
  const [track, setTrack] = useState(null);
  const [replace, setReplace] = useState(null); // { track, ctx }
  const { userAccount } = useAudioPlayer();
  const { locked } = useSecurity();
  const sessionOk = isAccountValid(userAccount);

  // Logout, sessão revogada ou bloqueio fecham o seletor (ele não pode ficar sobre o login nem a tela de PIN)
  useEffect(() => {
    if (!sessionOk || locked) {
      setTrack(null);
      setReplace(null);
    }
  }, [sessionOk, locked]);

  const openAddToPlaylist = useCallback((t) => {
    if (t?.id) setTrack(t);
  }, []);
  const openReplaceTrack = useCallback((t, ctx) => {
    if (t?.id && ctx?.playlistId) setReplace({ track: t, ctx });
  }, []);
  const close = useCallback(() => setTrack(null), []);
  const closeReplace = useCallback(() => setReplace(null), []);

  const value = useMemo(() => ({ openAddToPlaylist, openReplaceTrack }), [openAddToPlaylist, openReplaceTrack]);

  return (
    <PlaylistPickerContext.Provider value={value}>
      {children}
      {/* key: cada faixa abre o seletor do zero (duplicata/novo nome da faixa anterior não sobram) */}
      <AddToPlaylistModal key={track?.id ?? "add-closed"} track={track} onClose={close} />
      <ReplaceTrackModal key={replace?.track.id ?? "replace-closed"} track={replace?.track} ctx={replace?.ctx} onClose={closeReplace} />
    </PlaylistPickerContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useAddToPlaylist = () => useContext(PlaylistPickerContext);
