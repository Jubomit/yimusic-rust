import { useState, useMemo } from "react";
import { PRIVATE_PLAYLISTS_KEY, SAVED_PLAYLISTS_KEY, readStringArray, readJson, writeJson, removeKeys } from "./storage";

// Playlists privadas: ocultas só no app (nada muda no YouTube)
export const usePrivatePlaylists = () => {
  const [privatePlaylistIds, setPrivatePlaylistIds] = useState(() => readStringArray(PRIVATE_PLAYLISTS_KEY));

  const privateSet = useMemo(() => new Set(privatePlaylistIds), [privatePlaylistIds]);
  const isPlaylistPrivate = (id) => !!id && privateSet.has(id);

  // Retorna true se a playlist ficou privada, false se voltou a ficar visível
  const togglePrivatePlaylist = (id) => {
    if (typeof id !== "string" || !id || id === "LM") return false;
    const makePrivate = !privatePlaylistIds.includes(id);
    const next = makePrivate ? [...privatePlaylistIds, id] : privatePlaylistIds.filter((x) => x !== id);
    setPrivatePlaylistIds(next);
    writeJson(PRIVATE_PLAYLISTS_KEY, next);
    return makePrivate;
  };

  const resetPrivatePlaylists = () => {
    setPrivatePlaylistIds([]);
    removeKeys(PRIVATE_PLAYLISTS_KEY);
  };

  return { privatePlaylistIds, privateSet, isPlaylistPrivate, togglePrivatePlaylist, resetPrivatePlaylists };
};

// Playlists salvas da comunidade: referências locais (localStorage) a playlists de outras pessoas.
// Nada muda no YouTube: o app guarda {id, título, capa...} e abre a playlist pública pelo id.
export const useSavedPlaylists = () => {
  const [savedPlaylists, setSavedPlaylists] = useState(() => readJson(SAVED_PLAYLISTS_KEY) || []);

  const savedIds = useMemo(() => new Set((savedPlaylists || []).map((p) => p.id)), [savedPlaylists]);
  const isPlaylistSaved = (id) => !!id && savedIds.has(id);

  const saveCommunityPlaylist = (pl) => {
    if (!pl || typeof pl.id !== "string" || !pl.id || savedIds.has(pl.id)) return false;
    const entry = {
      id: pl.id,
      kind: pl.kind || "playlist",
      browseId: pl.browseId || "",
      title: pl.title || "Playlist",
      subtitle: pl.subtitle || "Salva da comunidade",
      cover: pl.cover || "",
      savedAt: Date.now()
    };
    const next = [entry, ...savedPlaylists];
    setSavedPlaylists(next);
    writeJson(SAVED_PLAYLISTS_KEY, next);
    return true;
  };

  const removeSavedPlaylist = (id) => {
    if (typeof id !== "string" || !id) return;
    const next = savedPlaylists.filter((p) => p.id !== id);
    setSavedPlaylists(next);
    writeJson(SAVED_PLAYLISTS_KEY, next);
  };

  return { savedPlaylists, savedIds, isPlaylistSaved, saveCommunityPlaylist, removeSavedPlaylist };
};
