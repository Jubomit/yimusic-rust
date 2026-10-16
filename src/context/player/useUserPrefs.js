import { useState, useMemo } from "react";
import { PRIVATE_PLAYLISTS_KEY, DISCORD_KEY, readStringArray, writeJson, removeKeys } from "./storage";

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

// Discord RPC: só preferência salva (sem integração ainda); desativado por padrão
export const useDiscordPref = () => {
  const [discordRpcEnabled, setDiscordRpcState] = useState(() => {
    try {
      return localStorage.getItem(DISCORD_KEY) === "true";
    } catch {
      return false;
    }
  });

  const setDiscordRpcEnabled = (enabled) => {
    setDiscordRpcState(!!enabled);
    try {
      localStorage.setItem(DISCORD_KEY, enabled ? "true" : "false");
    } catch {
      /* sem armazenamento: vale só nesta sessão */
    }
  };

  const resetDiscordPref = () => {
    setDiscordRpcState(false);
    removeKeys(DISCORD_KEY);
  };

  return { discordRpcEnabled, setDiscordRpcEnabled, resetDiscordPref };
};
